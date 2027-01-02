//! Everything about sending files. Sibling module of sender.rs.
//! Caches open file handles and sizes (never contents).
//! Linux plaintext HTTP/1 uses sendfile (see sendfile.rs), everything else copies in chunks.
use super::sender::{Http1Sender, HttpSenderTrait, SendingFileResults};
#[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
use super::sender::Http2Sender;
use crate::http::FileRSender;
use crate::http::status_code::HttpStatusCode;
use water_http_utils::request::HttpMethod;
use std::sync::Arc;
#[cfg(feature = "use_io_uring")]
use crate::server::WRITING_FILES_BUF_LEN as CHUNK_URING;

/// read buffer per download on the copying path
#[cfg(all(target_os = "linux", not(feature = "use_io_uring")))]
const CHUNK: usize = 16 * 1024;
/// without a page cache probe every read is a thread hop, so read more per hop
#[cfg(all(not(target_os = "linux"), not(feature = "use_io_uring")))]
const CHUNK: usize = 64 * 1024;

struct Opened {
    file: Arc<std::fs::File>,
    #[cfg(feature = "use_io_uring")]
    path: std::path::PathBuf,
    content_type: Option<&'static str>,
    file_size: usize,
    start: usize,
    len: usize,
    encoding: Option<&'static str>,
    vary: bool,
}

#[derive(Clone)]
struct Handle {
    file: Arc<std::fs::File>,
    size: usize,
    modified: std::time::SystemTime,
}

struct CacheEntry {
    at: std::time::Instant,
    /// None means missing or not a regular file
    main: Option<Handle>,
    not_found: bool,
    /// Cached once per file per REVALIDATE window so `extension.to_lowercase()` doesn't run per request
    content_type: Option<&'static str>,
    /// Precompressed siblings matching `ENCODINGS` order: [br, zst, gz]
    sidecars: [Option<Handle>; ENCODINGS.len()],
    #[cfg(feature = "use_io_uring")]
    sidecar_paths: [Option<std::path::PathBuf>; ENCODINGS.len()],
    sidecars_checked: bool,
}

/// how long a handle (or a "not found") is trusted
const REVALIDATE: std::time::Duration = std::time::Duration::from_secs(1);
/// per worker thread, keep well below `ulimit -n` / workers
const MAX_HANDLES: usize = 256;

thread_local! {
    static HANDLES: std::cell::RefCell<
        std::collections::HashMap<std::path::PathBuf, CacheEntry>
    > = Default::default();
}

#[cfg(not(feature = "use_io_uring"))]
thread_local! {
    static SCRATCH: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Reusable `CHUNK`-sized buffer kept initialized so we neither allocate nor zero-fill per request.
/// Safe to hold across `.await` points (does not keep a `RefCell` borrow alive) and `Send`.
#[cfg(not(feature = "use_io_uring"))]
struct ScratchBuf(Vec<u8>);

#[cfg(not(feature = "use_io_uring"))]
impl ScratchBuf {
    fn take(want: usize) -> Self {
        let mut buf = SCRATCH.with(|s| std::mem::take(&mut *s.borrow_mut()));
        if buf.len() < want {
            buf.resize(CHUNK.max(want), 0);
        }
        Self(buf)
    }

    fn take_inner(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.0)
    }

    fn restore(&mut self, buf: Vec<u8>) {
        self.0 = buf;
    }
}

#[cfg(not(feature = "use_io_uring"))]
impl Drop for ScratchBuf {
    fn drop(&mut self) {
        if self.0.len() >= CHUNK {
            let returned = std::mem::take(&mut self.0);
            SCRATCH.with(|s| {
                let mut slot = s.borrow_mut();
                if slot.len() < returned.len() {
                    *slot = returned;
                }
            });
        }
    }
}

/// open + stat a regular file, distinguishing ENOENT from other errors
fn open_file_uncached(path: &std::path::Path) -> (Option<Handle>, bool) {
    match std::fs::File::open(path) {
        Ok(file) => {
            let handle = file.metadata().ok().and_then(|meta| {
                meta.is_file().then(|| Handle {
                    size: meta.len() as usize,
                    modified: meta.modified().unwrap_or(std::time::UNIX_EPOCH),
                    file: Arc::new(file),
                })
            });
            (handle, false)
        }
        Err(e) => (None, e.kind() == std::io::ErrorKind::NotFound),
    }
}

fn new_cache_entry(path: &std::path::Path, now: std::time::Instant) -> CacheEntry {
    let (main, not_found) = open_file_uncached(path);
    let content_type = if main.is_some() {
        crate::util::content_type_from_file_path(&path)
    } else {
        None
    };
    CacheEntry {
        at: now,
        main,
        not_found,
        content_type,
        sidecars: [const { None }; ENCODINGS.len()],
        #[cfg(feature = "use_io_uring")]
        sidecar_paths: [const { None }; ENCODINGS.len()],
        sidecars_checked: false,
    }
}

fn write_file_head<S: HttpSenderTrait>(sender: &mut S, opened: &Opened, disposition: Option<&String>) {
    let partial = opened.len != opened.file_size;
    sender.send_status_code(if partial {
        HttpStatusCode::PARTIAL_CONTENT
    } else {
        HttpStatusCode::OK
    });
    let content_type = opened.content_type.unwrap_or("application/octet-stream");
    sender.set_header_ef("Content-Type", content_type.as_bytes());
    // a CR or LF would let a file name inject headers
    if let Some(d) = disposition.filter(|d| !d.contains(['\r', '\n'])) {
        sender.set_header_ef("Content-Disposition", d);
    }
    if let Some(encoding) = opened.encoding {
        sender.set_header_ef("Content-Encoding", encoding);
    }
    if opened.vary {
        sender.set_header_ef("Vary", "Accept-Encoding");
    }
    if partial {
        let last = opened.start + opened.len - 1;
        sender.set_header("Content-Range",
                          format_args!("bytes {}-{}/{}", opened.start, last, opened.file_size));
    }
    sender.set_header_ef("Content-Length", opened.len);
}

/// server preference, used when the client's q values are equal
const ENCODINGS: [(&str, &str); 3] = [("br", ".br"), ("zstd", ".zst"), ("gzip", ".gz")];

fn is_compressible(content_type: Option<&str>) -> bool {
    let Some(ct) = content_type else { return false };
    ct.starts_with("text/")
        || ["application/json", "application/javascript", "application/xml",
        "application/xhtml+xml", "application/manifest+json",
        "application/wasm", "image/svg+xml"]
        .iter()
        .any(|t| ct.starts_with(t))
}

/// q value of `name` in Accept-Encoding, None if not listed
fn quality(header: &str, name: &str) -> Option<f32> {
    header.split(',').find_map(|item| {
        let mut parts = item.split(';');
        if !parts.next()?.trim().eq_ignore_ascii_case(name) {
            return None;
        }
        // only `q` is meaningful, other parameters (e.g. "level=9") are ignored
        let q = parts.find_map(|p| {
            let (key, value) = p.split_once('=')?;
            key.trim().eq_ignore_ascii_case("q").then(|| value.trim())
        });
        Some(match q {
            None => 1.0,
            Some(v) => v.parse::<f32>().ok().filter(|q| (0.0..=1.0).contains(q)).unwrap_or(0.0),
        })
    })
}

/// acceptable encodings, best first, without heap allocation.
/// Each entry holds `(quality, ENCODINGS index, encoding name)`.
fn ranked(header: &str) -> [Option<(f32, usize, &'static str)>; ENCODINGS.len()] {
    let any = quality(header, "*");
    let identity = quality(header, "identity").unwrap_or(0.0);
    let mut list = [const { None }; ENCODINGS.len()];
    for (idx, (name, _)) in ENCODINGS.iter().enumerate() {
        if let Some(q) = quality(header, name).or(any) {
            if q > 0.0 && q >= identity {
                list[idx] = Some((q, idx, *name));
            }
        }
    }
    // stable sort: ties keep the order of ENCODINGS
    list.sort_by(|a, b| {
        let q = |x: &Option<(f32, usize, &str)>| x.map_or(0.0, |v| v.0);
        q(b).total_cmp(&q(a))
    });
    list
}

/// populates precompressed siblings directly on the cache entry so negative
/// lookups never evict real files from `HANDLES`.
fn populate_sidecars(path: &std::path::Path, original: &Handle, entry: &mut CacheEntry) {
    for (idx, (_, suffix)) in ENCODINGS.iter().enumerate() {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        let name = std::path::PathBuf::from(name);
        let (handle, _) = open_file_uncached(&name);
        if let Some(h) = handle.filter(|h| h.modified >= original.modified) {
            entry.sidecars[idx] = Some(h);
            #[cfg(feature = "use_io_uring")]
            {
                entry.sidecar_paths[idx] = Some(name);
            }
        }
    }
    entry.sidecars_checked = true;
}

/// Opens the file or its precompressed sibling and resolves the range.
/// Nothing is written to the response here.
fn open_for_sending(
    path: &std::path::Path,
    explicit_range: Option<(Option<usize>, Option<usize>)>,
    raw_range: Option<&str>,
    may_encode: bool,
    accept_encoding: Option<&str>,
    default_chunk: usize,
) -> Result<Opened, SendingFileResults> {
    if path.file_name().is_none() {
        return Err(SendingFileResults::FileNotFound);
    }
    let now = std::time::Instant::now();
    HANDLES.with(|cache| {
        let mut cache = cache.borrow_mut();
        let entry = match cache.get_mut(path) {
            Some(entry) => {
                if now.duration_since(entry.at) >= REVALIDATE {
                    *entry = new_cache_entry(path, now);
                }
                entry
            }
            None => {
                if cache.len() >= MAX_HANDLES {
                    cache.retain(|_, e| now.duration_since(e.at) < REVALIDATE);
                    if cache.len() >= MAX_HANDLES {
                        if let Some(old_key) = cache.keys().next().cloned() {
                            cache.remove(&old_key);
                        }
                    }
                }
                cache.entry(path.to_path_buf()).or_insert_with(|| new_cache_entry(path, now))
            }
        };

        let Some(ref main_handle) = entry.main else {
            return Err(if entry.not_found {
                SendingFileResults::FileNotFound
            } else {
                SendingFileResults::ErrorWhileOpeningTheFile
            });
        };

        let content_type = entry.content_type;
        let vary = may_encode && is_compressible(content_type);
        let original_size = main_handle.size;

        // Resolve byte range against the original file size before considering sidecars.
        let resolved_range: Option<(usize, usize)> = match explicit_range {
            Some((from, to)) => {
                let start = from.unwrap_or(0);
                let fallback = start.saturating_add(default_chunk);
                let end = to.filter(|&e| e >= start).unwrap_or(fallback).min(original_size);
                if start >= original_size || end == start {
                    return Err(SendingFileResults::RangesNotSatisfied);
                }
                Some((start, end))
            }
            None => match raw_range.and_then(|h| crate::util::parse_range(h, original_size)) {
                Some(Ok((start, end))) => Some((start, end)),
                Some(Err(())) => return Err(SendingFileResults::RangesNotSatisfied),
                None => None,
            },
        };

        let mut chosen_handle: Option<Handle> = None;
        #[cfg(feature = "use_io_uring")]
        let mut chosen_path: Option<std::path::PathBuf> = None;
        let mut encoding = None;

        if vary && resolved_range.is_none() {
            if let Some(accept) = accept_encoding {
                if !entry.sidecars_checked {
                    let original = main_handle.clone();
                    populate_sidecars(path, &original, entry);
                }
                for (_, idx, name) in ranked(accept).into_iter().flatten() {
                    if let Some(ref hit) = entry.sidecars[idx] {
                        chosen_handle = Some(hit.clone());
                        #[cfg(feature = "use_io_uring")]
                        {
                            chosen_path = entry.sidecar_paths[idx].clone();
                        }
                        encoding = Some(name);
                        break;
                    }
                }
            }
        }

        let handle = chosen_handle.unwrap_or_else(|| entry.main.as_ref().unwrap().clone());
        #[cfg(feature = "use_io_uring")]
        let chosen = chosen_path.unwrap_or_else(|| path.to_path_buf());

        let file_size = handle.size;
        let (start, end) = resolved_range.unwrap_or((0, file_size));

        Ok(Opened {
            file: handle.file,
            #[cfg(feature = "use_io_uring")]
            path: chosen,
            content_type,
            file_size,
            start,
            len: end - start,
            encoding,
            vary,
        })
    })
}

/// Set once if the kernel/filesystem rejects `RWF_NOWAIT`, avoiding a wasted syscall per chunk.
#[cfg(all(target_os = "linux", not(feature = "use_io_uring")))]
static NOWAIT_UNSUPPORTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(not(feature = "use_io_uring"))]
async fn spawn_read_at(
    file: &Arc<std::fs::File>,
    mut dst: Vec<u8>,
    want: usize,
    offset: u64,
) -> (Vec<u8>, std::io::Result<usize>) {
    let file = file.clone();
    match tokio::task::spawn_blocking(move || {
        #[cfg(unix)]
        let n = std::os::unix::fs::FileExt::read_at(&*file, &mut dst[..want], offset);
        #[cfg(windows)]
        let n = std::os::windows::fs::FileExt::seek_read(&*file, &mut dst[..want], offset);
        let res = match n {
            Ok(0) => Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof)),
            Ok(n) => Ok(n),
            Err(e) => Err(e),
        };
        (dst, res)
    })
    .await
    {
        Ok(pair) => pair,
        Err(e) => (Vec::new(), Err(std::io::Error::other(e))),
    }
}

/// Reads up to `want` bytes at `offset` into `dst` (already initialized with `dst.len() >= want`).
/// On Linux page cache hits are served inline without zero-filling or blocking pool hops.
#[cfg(not(feature = "use_io_uring"))]
async fn read_chunk_into(
    file: &Arc<std::fs::File>,
    #[cfg_attr(not(target_os = "linux"), allow(unused_mut))] mut dst: Vec<u8>,
    want: usize,
    offset: u64,
) -> (Vec<u8>, std::io::Result<usize>) {
    if want == 0 {
        return (dst, Ok(0));
    }

    #[cfg(target_os = "linux")]
    if !NOWAIT_UNSUPPORTED.load(std::sync::atomic::Ordering::Relaxed) {
        use std::os::fd::AsRawFd;
        let iov = libc::iovec { iov_base: dst.as_mut_ptr().cast(), iov_len: want };
        // SAFETY: iov points to `want` initialised bytes owned by `dst`
        let n = unsafe {
            libc::preadv2(file.as_raw_fd(), &iov, 1, offset as libc::off_t, libc::RWF_NOWAIT)
        };
        if n > 0 {
            return (dst, Ok(n as usize));
        }
        if n == 0 {
            return (dst, Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof)));
        }
        let err = std::io::Error::last_os_error();
        match err.raw_os_error() {
            Some(libc::EOPNOTSUPP) | Some(libc::EINVAL) => {
                NOWAIT_UNSUPPORTED.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            Some(libc::EAGAIN) => {}
            _ => return (dst, Err(err)),
        }
    }

    spawn_read_at(file, dst, want, offset).await
}

/// Owned variant for HTTP/2 (avoids zero-filling on Linux `preadv2` page-cache hits).
#[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
async fn read_chunk_owned(file: &Arc<std::fs::File>, left: usize, offset: u64) -> std::io::Result<Vec<u8>> {
    let want = left.min(CHUNK);
    if want == 0 {
        return Ok(Vec::new());
    }

    #[cfg(target_os = "linux")]
    if !NOWAIT_UNSUPPORTED.load(std::sync::atomic::Ordering::Relaxed) {
        use std::os::fd::AsRawFd;
        let mut buf = Vec::with_capacity(want);
        let iov = libc::iovec { iov_base: buf.as_mut_ptr().cast(), iov_len: want };
        // SAFETY: `buf` has capacity for `want` bytes and `preadv2` initializes the `n` bytes written.
        let n = unsafe {
            libc::preadv2(file.as_raw_fd(), &iov, 1, offset as libc::off_t, libc::RWF_NOWAIT)
        };
        if n > 0 {
            let n = n as usize;
            debug_assert!(n <= want);
            unsafe { buf.set_len(n); }
            return Ok(buf);
        }
        if n == 0 {
            return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof));
        }
        let err = std::io::Error::last_os_error();
        match err.raw_os_error() {
            Some(libc::EOPNOTSUPP) | Some(libc::EINVAL) => {
                NOWAIT_UNSUPPORTED.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            Some(libc::EAGAIN) => {}
            _ => return Err(err),
        }
    }

    let (mut buf, res) = spawn_read_at(file, vec![0u8; want], want, offset).await;
    let n = res?;
    buf.truncate(n);
    Ok(buf)
}

/// Inline Linux `sendfile(2)` helpers (previously referenced a missing `super::sendfile` module).
#[cfg(all(target_os = "linux", not(feature = "use_io_uring"), not(feature = "use_tokio_send")))]
type PlainTcpRef<'a> = &'a crate::server::sr_context::PlainTcpStream;
#[cfg(all(target_os = "linux", not(feature = "use_io_uring"), feature = "use_tokio_send"))]
type PlainTcpRef<'a> = &'a tokio::net::TcpStream;

#[cfg(all(target_os = "linux", not(feature = "use_io_uring")))]
mod linux_sendfile {
    use std::os::fd::AsRawFd;
    use super::PlainTcpRef;

    pub fn set_cork(stream: PlainTcpRef<'_>, on: bool) {
        let val: libc::c_int = if on { 1 } else { 0 };
        unsafe {
            libc::setsockopt(
                stream.as_raw_fd(),
                libc::IPPROTO_TCP,
                libc::TCP_CORK,
                (&val as *const libc::c_int).cast(),
                std::mem::size_of::<libc::c_int>() as libc::socklen_t,
            );
        }
    }

    pub fn abort(stream: PlainTcpRef<'_>) {
        let linger = libc::linger { l_onoff: 1, l_linger: 0 };
        unsafe {
            libc::setsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_LINGER,
                (&linger as *const libc::linger).cast(),
                std::mem::size_of::<libc::linger>() as libc::socklen_t,
            );
        }
    }

    pub async fn send_file(
        stream: PlainTcpRef<'_>,
        file: &std::fs::File,
        offset: u64,
        mut len: usize,
    ) -> std::io::Result<()> {
        let mut off: libc::off_t = offset as libc::off_t;
        while len > 0 {
            match stream.try_io(tokio::io::Interest::WRITABLE, || {
                let n = unsafe {
                    libc::sendfile(stream.as_raw_fd(), file.as_raw_fd(), &mut off, len)
                };
                if n > 0 {
                    Ok(n as usize)
                } else if n == 0 {
                    Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof))
                } else {
                    Err(std::io::Error::last_os_error())
                }
            }) {
                Ok(sent) => len -= sent,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    stream.writable().await?;
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

/// the raw socket, None for TLS
#[cfg(all(target_os = "linux", not(feature = "use_io_uring")))]
#[allow(unreachable_patterns)]
fn plain_tcp(stream: &crate::server::HttpStream) -> Option<PlainTcpRef<'_>> {
    match stream {
        crate::server::HttpStream::Async(s) => Some(s),
        _ => None,
    }
}

/// the response is incomplete, so the connection must not be reused (Linux plaintext only)
#[cfg(not(feature = "use_io_uring"))]
fn abort_connection<const H: usize, const Q: usize>(_sender: &mut Http1Sender<'_, '_, H, Q>) {
    #[cfg(target_os = "linux")]
    if let Some(stream) = plain_tcp(_sender.context.stream) {
        linux_sendfile::abort(stream);
    }
}

/// headers, then the body straight from the page cache to the socket
#[cfg(all(target_os = "linux", not(feature = "use_io_uring")))]
async fn send_zero_copy<const H: usize, const Q: usize>(
    sender: &mut Http1Sender<'_, '_, H, Q>,
    opened: &Opened,
) -> SendingFileResults {
    if let Some(stream) = plain_tcp(sender.context.stream) {
        linux_sendfile::set_cork(stream, true);
    }
    if sender.flush().await.is_err() {
        return SendingFileResults::ErrorWhileSendingBytesToClient;
    }
    let Some(stream) = plain_tcp(sender.context.stream) else {
        return SendingFileResults::ErrorWhileSendingBytesToClient;
    };
    let sent = linux_sendfile::send_file(stream, &opened.file, opened.start as u64, opened.len).await;
    linux_sendfile::set_cork(stream, false);
    if sent.is_err() {
        linux_sendfile::abort(stream);
        return SendingFileResults::ErrorWhileSendingBytesToClient;
    }
    SendingFileResults::Success
}

#[cfg(not(feature = "use_io_uring"))]
pub(super) async fn h1<const H: usize, const Q: usize>(
    sender: &mut Http1Sender<'_, '_, H, Q>,
    mut pc: FileRSender<'_>,
) -> SendingFileResults {
    let opened = {
        let headers = sender.context.request.headers();
        let accept = headers.get_as_str("Accept-Encoding");
        let raw_range = if pc.range.is_none() { headers.get_as_str("Range") } else { None };
        open_for_sending(
            pc.path,
            pc.range,
            raw_range.as_deref(),
            pc.edit_each_chunk.is_none(),
            accept.as_deref(),
            pc.buffer_size_for_reading_from_file_and_writing_to_stream,
        )
    };
    let opened = match opened {
        Ok(o) => o,
        Err(e) => return e,
    };

    if sender.context.request.method_kind() == HttpMethod::Head {
        write_file_head(sender, &opened, pc.content_disposition.as_ref());
        sender.extend_write_buffer(b"\r\n");
        return match sender.flush().await {
            Ok(()) => SendingFileResults::Success,
            Err(()) => SendingFileResults::ErrorWhileSendingBytesToClient,
        };
    }

    #[cfg(target_os = "linux")]
    {
        if pc.edit_each_chunk.is_none() && plain_tcp(sender.context.stream).is_some() {
            write_file_head(sender, &opened, pc.content_disposition.as_ref());
            sender.extend_write_buffer(b"\r\n");
            return send_zero_copy(sender, &opened).await;
        }
    }

    // copying path: TLS, edit_each_chunk, or not Linux
    let mut offset = opened.start as u64;
    let mut left = opened.len;
    let mut scratch = ScratchBuf::take(left.min(CHUNK));
    // read before writing the head, so a read error leaves the response untouched
    let want = left.min(CHUNK);
    let (buf, res) = read_chunk_into(&opened.file, scratch.take_inner(), want, offset).await;
    scratch.restore(buf);
    let Ok(n) = res else {
        return SendingFileResults::ReadingFileBytesError;
    };
    if let Some(ref mut callback) = pc.edit_each_chunk {
        callback(&mut scratch.0[..n]);
    }
    write_file_head(sender, &opened, pc.content_disposition.as_ref());
    sender.extend_write_buffer(b"\r\n");
    sender.extend_write_buffer(&scratch.0[..n]); // headers and first piece in one write
    if sender.flush().await.is_err() {
        return SendingFileResults::ErrorWhileSendingBytesToClient;
    }
    left -= n;
    offset += n as u64;

    while left > 0 {
        let want = left.min(CHUNK);
        let (buf, res) = read_chunk_into(&opened.file, scratch.take_inner(), want, offset).await;
        scratch.restore(buf);
        let Ok(n) = res else {
            abort_connection(sender);
            return SendingFileResults::ReadingFileBytesError;
        };
        if let Some(ref mut callback) = pc.edit_each_chunk {
            callback(&mut scratch.0[..n]);
        }
        if sender.write_bytes(&scratch.0[..n]).await.is_err() {
            return SendingFileResults::ErrorWhileSendingBytesToClient;
        }
        left -= n;
        offset += n as u64;
    }
    SendingFileResults::Success
}

#[cfg(feature = "use_io_uring")]
pub(super) async fn h1<const H: usize, const Q: usize>(
    sender: &mut Http1Sender<'_, '_, H, Q>,
    mut pc: FileRSender<'_>,
) -> SendingFileResults {
    let opened = {
        let headers = sender.context.request.headers();
        let accept = headers.get_as_str("Accept-Encoding");
        let raw_range = if pc.range.is_none() { headers.get_as_str("Range") } else { None };
        open_for_sending(
            pc.path,
            pc.range,
            raw_range.as_deref(),
            pc.edit_each_chunk.is_none(),
            accept.as_deref(),
            pc.buffer_size_for_reading_from_file_and_writing_to_stream,
        )
    };
    let opened = match opened {
        Ok(o) => o,
        Err(e) => return e,
    };
    let Ok(file) = tokio_uring::fs::File::open(&opened.path).await else {
        return SendingFileResults::ErrorWhileOpeningTheFile;
    };
    write_file_head(sender, &opened, pc.content_disposition.as_ref());
    sender.extend_write_buffer(b"\r\n");
    if sender.flush().await.is_err() {
        return SendingFileResults::ErrorWhileSendingBytesToClient;
    }
    if sender.context.request.method_kind() == HttpMethod::Head {
        return SendingFileResults::Success;
    }

    let mut offset = opened.start as u64;
    let mut left = opened.len;
    let mut buffer = vec![0u8; CHUNK_URING.min(left)];
    while left > 0 {
        let (res, returned) = file.read_at(buffer, offset).await;
        buffer = returned;
        let size = match res {
            Ok(0) | Err(_) => return SendingFileResults::ReadingFileBytesError,
            Ok(n) => n.min(left),
        };
        if let Some(ref mut callback) = pc.edit_each_chunk {
            callback(&mut buffer[..size]);
        }
        if sender.write_bytes(&buffer[..size]).await.is_err() {
            return SendingFileResults::ErrorWhileSendingBytesToClient;
        }
        offset += size as u64;
        left -= size;
    }
    SendingFileResults::Success
}

#[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
pub(super) async fn h2<const H: usize, const Q: usize>(
    sender: &mut Http2Sender<'_, '_, H, Q>,
    mut pc: FileRSender<'_>,
) -> SendingFileResults {
    let opened = {
        let accept = sender.context.get_from_headers_as_str("Accept-Encoding");
        let raw_range = if pc.range.is_none() {
            sender.context.get_from_headers_as_str("Range")
        } else {
            None
        };
        open_for_sending(
            pc.path,
            pc.range,
            raw_range,
            pc.edit_each_chunk.is_none(),
            accept,
            pc.buffer_size_for_reading_from_file_and_writing_to_stream,
        )
    };
    let opened = match opened {
        Ok(o) => o,
        Err(e) => return e,
    };

    if sender.is_head() {
        write_file_head(sender, &opened, pc.content_disposition.as_ref());
        return match sender.end_head() {
            Ok(()) => SendingFileResults::Success,
            Err(()) => SendingFileResults::ErrorWhileSendingBytesToClient,
        };
    }

    let mut offset = opened.start as u64;
    let mut left = opened.len;
    let mut head_sent = false;

    loop {
        // h2 takes ownership of each piece
        let Ok(mut buf) = read_chunk_owned(&opened.file, left, offset).await else {
            return SendingFileResults::ReadingFileBytesError;
        };
        if let Some(ref mut callback) = pc.edit_each_chunk {
            callback(&mut buf);
        }
        if !head_sent {
            write_file_head(sender, &opened, pc.content_disposition.as_ref());
            if sender.write_headers_and_get_ready().await.is_err() {
                return SendingFileResults::ErrorWhileSendingBytesToClient;
            }
            head_sent = true;
        }
        left -= buf.len();
        offset += buf.len() as u64;
        // waits for flow control, so a slow client can't pile up data
        if sender.send_bytes(buf.into(), left == 0).await.is_err() {
            return SendingFileResults::ErrorWhileSendingBytesToClient;
        }
        if left == 0 {
            return SendingFileResults::Success;
        }
    }
}

impl<const H: usize, const Q: usize> Http1Sender<'_, '_, H, Q> {
    pub async fn start_chunked(&mut self, content_type: &'static str) -> Result<(), ()> {
        self.send_status_code(HttpStatusCode::OK);
        self.set_header_ef("Content-Type", content_type);
        self.set_header_ef("Transfer-Encoding", "chunked");
        self.extend_write_buffer(b"\r\n");
        self.flush().await
    }

    pub async fn send_chunk(&mut self, data: &[u8]) -> Result<(), ()> {
        // an empty chunk would end the body, and HEAD has no body
        if data.is_empty() || self.context.request.method_kind() == HttpMethod::Head {
            return Ok(());
        }
        self.extend_write_buffer(format!("{:X}\r\n", data.len()).as_bytes());
        self.extend_write_buffer(data);
        self.extend_write_buffer(b"\r\n");
        self.flush().await
    }

    pub async fn end_chunked(&mut self) -> Result<(), ()> {
        if self.context.request.method_kind() != HttpMethod::Head {
            self.extend_write_buffer(b"0\r\n\r\n");
        }
        self.flush().await
    }
}