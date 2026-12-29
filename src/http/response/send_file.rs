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

struct Opened<'p> {
    file: Arc<std::fs::File>,
    #[cfg(feature = "use_io_uring")]
    path: std::path::PathBuf,
    content_type: Option<&'p str>,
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

/// how long a handle (or a "not found") is trusted
const REVALIDATE: std::time::Duration = std::time::Duration::from_secs(1);
/// per worker thread, keep well below `ulimit -n` / workers
const MAX_HANDLES: usize = 256;

thread_local! {
    static HANDLES: std::cell::RefCell<
        std::collections::HashMap<std::path::PathBuf, (std::time::Instant, Option<Handle>)>
    > = Default::default();
}

/// open + stat at most once per second per file and worker
fn open_regular(path: &std::path::Path) -> Option<Handle> {
    let now = std::time::Instant::now();
    HANDLES.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((at, handle)) = cache.get(path) {
            if now.duration_since(*at) < REVALIDATE {
                return handle.clone();
            }
        }
        let handle = std::fs::File::open(path).ok().and_then(|file| {
            let meta = file.metadata().ok()?;
            meta.is_file().then(|| Handle {
                size: meta.len() as usize,
                modified: meta.modified().unwrap_or(std::time::UNIX_EPOCH),
                file: Arc::new(file),
            })
        });
        if cache.len() >= MAX_HANDLES {
            cache.clear();
        }
        cache.insert(path.to_path_buf(), (now, handle.clone()));
        handle
    })
}

fn write_file_head<S: HttpSenderTrait>(sender: &mut S, opened: &Opened<'_>, disposition: Option<&String>) {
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

/// acceptable encodings, best first, without heap allocation
fn ranked(header: &str) -> [Option<(f32, &'static str, &'static str)>; 3] {
    let any = quality(header, "*");
    let identity = quality(header, "identity").unwrap_or(0.0);
    let mut list = ENCODINGS.map(|(name, suffix)| {
        let q = quality(header, name).or(any)?;
        (q > 0.0 && q >= identity).then_some((q, name, suffix))
    });
    // stable sort: ties keep the order of ENCODINGS
    list.sort_by(|a, b| {
        let q = |x: &Option<(f32, &str, &str)>| x.map_or(0.0, |v| v.0);
        q(b).total_cmp(&q(a))
    });
    list
}

/// precompressed sibling, ignored when older than the original
fn open_sidecar(path: &std::path::Path, suffix: &str, original: &Handle) -> Option<(std::path::PathBuf, Handle)> {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    let name = std::path::PathBuf::from(name);
    let handle = open_regular(&name)?;
    (handle.modified >= original.modified).then_some((name, handle))
}

/// Opens the file or its precompressed sibling and resolves the range.
/// Nothing is written to the response here.
fn open_for_sending<'p>(
    path: &'p std::path::Path,
    range: Option<(Option<usize>, Option<usize>)>,
    may_encode: bool,
    accept_encoding: Option<&str>,
    default_chunk: usize,
) -> Result<Opened<'p>, SendingFileResults> {
    if path.file_name().is_none() {
        return Err(SendingFileResults::FileNotFound);
    }
    let Some(mut handle) = open_regular(path) else {
        return Err(SendingFileResults::ErrorWhileOpeningTheFile);
    };
    let content_type = crate::util::content_type_from_file_path(&path);
    let vary = may_encode && is_compressible(content_type);
    #[cfg(feature = "use_io_uring")]
        let mut chosen = path.to_path_buf();
    let mut encoding = None;

    if vary && range.is_none() {
        if let Some(accept) = accept_encoding {
            for (_, name, suffix) in ranked(accept).into_iter().flatten() {
                if let Some((_sidecar, hit)) = open_sidecar(path, suffix, &handle) {
                    handle = hit;
                    #[cfg(feature = "use_io_uring")]
                    {
                        chosen = _sidecar;
                    }
                    encoding = Some(name);
                    break;
                }
            }
        }
    }

    let file_size = handle.size;
    let (start, end) = match range {
        None => (0, file_size),
        Some((from, to)) => {
            let start = from.unwrap_or(0);
            let fallback = start.saturating_add(default_chunk);
            let end = to.filter(|&e| e >= start).unwrap_or(fallback).min(file_size);
            if start >= file_size || end == start {
                return Err(SendingFileResults::RangesNotSatisfied);
            }
            (start, end)
        }
    };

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
}

/// Reads the next piece. On Linux page cache hits are served inline,
/// everything else goes to the blocking pool.
#[cfg(not(feature = "use_io_uring"))]
async fn read_chunk(file: &Arc<std::fs::File>, buf: &mut Vec<u8>, left: usize, offset: u64) -> std::io::Result<()> {
    let want = left.min(CHUNK);
    buf.resize(want, 0);
    if want == 0 {
        return Ok(());
    }

    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        let iov = libc::iovec { iov_base: buf.as_mut_ptr().cast(), iov_len: want };
        // SAFETY: iov points to `want` initialised bytes owned by `buf`
        let n = unsafe {
            libc::preadv2(file.as_raw_fd(), &iov, 1, offset as libc::off_t, libc::RWF_NOWAIT)
        };
        if n > 0 {
            buf.truncate(n as usize);
            return Ok(());
        }
    }

    let file = file.clone();
    let mut owned = std::mem::take(buf);
    *buf = tokio::task::spawn_blocking(move || {
        #[cfg(unix)]
            let n = std::os::unix::fs::FileExt::read_at(&*file, &mut owned, offset)?;
        #[cfg(windows)]
            let n = std::os::windows::fs::FileExt::seek_read(&*file, &mut owned, offset)?;
        if n == 0 {
            return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof));
        }
        owned.truncate(n);
        Ok(owned)
    })
        .await
        .map_err(std::io::Error::other)??;
    Ok(())
}

/// the raw socket, None for TLS
#[cfg(all(target_os = "linux", not(feature = "use_io_uring")))]
#[allow(unreachable_patterns)]
fn plain_tcp(stream: &crate::server::connection::WaterStream) -> Option<&tokio::net::TcpStream> {
    match stream {
        crate::server::connection::WaterStream::TOStream(s) => Some(s),
        _ => None,
    }
}

/// the response is incomplete, so the connection must not be reused (Linux plaintext only)
#[cfg(not(feature = "use_io_uring"))]
fn abort_connection<const H: usize, const Q: usize>(_sender: &mut Http1Sender<'_, '_, H, Q>) {
    #[cfg(target_os = "linux")]
    if let Some(stream) = plain_tcp(_sender.context.stream) {
        super::sendfile::abort(stream);
    }
}

/// headers, then the body straight from the page cache to the socket
#[cfg(all(target_os = "linux", not(feature = "use_io_uring")))]
async fn send_zero_copy<const H: usize, const Q: usize>(
    sender: &mut Http1Sender<'_, '_, H, Q>,
    opened: &Opened<'_>,
) -> SendingFileResults {
    use super::sendfile;
    if let Some(stream) = plain_tcp(sender.context.stream) {
        sendfile::set_cork(stream, true);
    }
    if sender.flush().await.is_err() {
        return SendingFileResults::ErrorWhileSendingBytesToClient;
    }
    let Some(stream) = plain_tcp(sender.context.stream) else {
        return SendingFileResults::ErrorWhileSendingBytesToClient;
    };
    let sent = sendfile::send_file(stream, &[], &opened.file, opened.start as u64, opened.len).await;
    sendfile::set_cork(stream, false);
    if sent.is_err() {
        sendfile::abort(stream);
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
        let accept = sender.context.request.headers().get_as_str("Accept-Encoding");
        open_for_sending(pc.path, pc.range, pc.edit_each_chunk.is_none(), accept.as_deref(),
                         pc.buffer_size_for_reading_from_file_and_writing_to_stream)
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
    let mut buf = Vec::with_capacity(left.min(CHUNK));
    // read before writing the head, so a read error leaves the response untouched
    if read_chunk(&opened.file, &mut buf, left, offset).await.is_err() {
        return SendingFileResults::ReadingFileBytesError;
    }
    if let Some(ref mut callback) = pc.edit_each_chunk {
        callback(&mut buf);
    }
    write_file_head(sender, &opened, pc.content_disposition.as_ref());
    sender.extend_write_buffer(b"\r\n");
    sender.extend_write_buffer(&buf); // headers and first piece in one write
    if sender.flush().await.is_err() {
        return SendingFileResults::ErrorWhileSendingBytesToClient;
    }
    left -= buf.len();
    offset += buf.len() as u64;

    while left > 0 {
        if read_chunk(&opened.file, &mut buf, left, offset).await.is_err() {
            abort_connection(sender);
            return SendingFileResults::ReadingFileBytesError;
        }
        if let Some(ref mut callback) = pc.edit_each_chunk {
            callback(&mut buf);
        }
        if sender.write_bytes(&buf).await.is_err() {
            return SendingFileResults::ErrorWhileSendingBytesToClient;
        }
        left -= buf.len();
        offset += buf.len() as u64;
    }
    SendingFileResults::Success
}

#[cfg(feature = "use_io_uring")]
pub(super) async fn h1<const H: usize, const Q: usize>(
    sender: &mut Http1Sender<'_, '_, H, Q>,
    mut pc: FileRSender<'_>,
) -> SendingFileResults {
    let opened = {
        let accept = sender.context.request.headers().get_as_str("Accept-Encoding");
        open_for_sending(pc.path, pc.range, pc.edit_each_chunk.is_none(), accept.as_deref(),
                         pc.buffer_size_for_reading_from_file_and_writing_to_stream)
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
        open_for_sending(pc.path, pc.range, pc.edit_each_chunk.is_none(), accept.as_deref(),
                         pc.buffer_size_for_reading_from_file_and_writing_to_stream)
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
        let mut buf = Vec::new();
        if read_chunk(&opened.file, &mut buf, left, offset).await.is_err() {
            return SendingFileResults::ReadingFileBytesError;
        }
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