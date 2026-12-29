//! Everything about sending files. Sibling module of sender.rs.
use super::sender::{Http1Sender, HttpSenderTrait, SendingFileResults};
#[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
use super::sender::Http2Sender;
use crate::http::FileRSender;
use crate::http::status_code::HttpStatusCode;
use water_http_utils::request::HttpMethod;
#[cfg(feature = "use_io_uring")]
use crate::server::WRITING_FILES_BUF_LEN;

struct Opened<'p> {
    file: std::fs::File,
    content_type: Option<&'p str>,
    file_size: usize, // size of the representation being sent
    start: usize,
    len: usize,
    encoding: Option<&'static str>,
    vary: bool,
}

fn open_regular(path: &std::path::Path) -> Option<(std::fs::File, usize)> {
    let file = std::fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    meta.is_file().then(|| (file, meta.len() as usize))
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
    if let Some(d) = disposition {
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

/// first chunk leaves in the same write as the headers
const FIRST_CHUNK: usize = 16 * 1024;
/// upper bound of the read buffer per active download
const CHUNK: usize = 64 * 1024;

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
fn open_sidecar(
    path: &std::path::Path,
    suffix: &str,
    original: &std::fs::File,
) -> Option<(std::fs::File, usize)> {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    let (file, size) = open_regular(name.as_ref())?;
    let fresh = file.metadata().ok()?.modified().ok()?
        >= original.metadata().ok()?.modified().ok()?;
    fresh.then_some((file, size))
}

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
    let Some((mut file, mut file_size)) = open_regular(path) else {
        return Err(SendingFileResults::ErrorWhileOpeningTheFile);
    };
    let content_type = crate::util::content_type_from_file_path(&path);
    let vary = may_encode && is_compressible(content_type);
    let mut encoding = None;

    if vary && range.is_none() {
        if let Some(accept) = accept_encoding {
            for (_, name, suffix) in ranked(accept).into_iter().flatten() {
                if let Some((f, size)) = open_sidecar(path, suffix, &file) {
                    (file, file_size, encoding) = (f, size, Some(name));
                    break;
                }
            }
        }
    }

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

    Ok(Opened { file, content_type, file_size, start, len: end - start, encoding, vary })
}

/// positional read, available under a different name on each platform
#[cfg(all(unix, not(feature = "use_io_uring")))]
fn read_at(file: &std::fs::File, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(file, buf, offset)
}

#[cfg(all(windows, not(feature = "use_io_uring")))]
fn read_at(file: &std::fs::File, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(file, buf, offset)
}

/// Reads up to `want` bytes at `offset`. Cached data is read inline,
/// only a page cache miss goes to the blocking pool.
#[cfg(not(feature = "use_io_uring"))]
async fn read_chunk(
    file: &std::sync::Arc<std::fs::File>,
    mut buf: Vec<u8>,
    want: usize,
    offset: u64,
) -> std::io::Result<Vec<u8>> {
    buf.resize(want, 0);

    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        let iov = libc::iovec { iov_base: buf.as_mut_ptr().cast(), iov_len: want };
        // SAFETY: iov points to `want` initialised bytes owned by `buf`
        let n = unsafe {
            libc::preadv2(file.as_raw_fd(), &iov, 1, offset as libc::off_t, libc::RWF_NOWAIT)
        };
        if n > 0 || want == 0 {
            buf.truncate(n.max(0) as usize);
            return Ok(buf);
        }
    }

    // miss, unsupported filesystem, or unexpected end: the normal read decides
    let file = file.clone();
    tokio::task::spawn_blocking(move || {
        let n = read_at(&file, &mut buf, offset)?;
        if n == 0 && want > 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        buf.truncate(n);
        Ok(buf)
    })
        .await
        .map_err(std::io::Error::other)?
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

    let mut offset = opened.start as u64;
    let mut left = opened.len;
    // a duplicate handle, so `opened` can still be borrowed below
    let Ok(handle) = opened.file.try_clone() else {
        return SendingFileResults::ErrorWhileOpeningTheFile;
    };
    let file = std::sync::Arc::new(handle);

    // read before writing the head, so a read error leaves the response untouched
    let first = left.min(FIRST_CHUNK);
    let Ok(mut buf) = read_chunk(&file, Vec::with_capacity(left.min(CHUNK)), first, offset).await else {
        return SendingFileResults::ReadingFileBytesError;
    };
    if let Some(ref mut callback) = pc.edit_each_chunk {
        callback(&mut buf);
    }
    write_file_head(sender, &opened, pc.content_disposition.as_ref());
    sender.extend_write_buffer(b"\r\n");
    sender.extend_write_buffer(&buf);
    if sender.flush().await.is_err() {
        return SendingFileResults::ErrorWhileSendingBytesToClient;
    }
    offset += buf.len() as u64;
    left -= buf.len();

    while left > 0 {
        buf = match read_chunk(&file, buf, left.min(CHUNK), offset).await {
            Ok(b) => b,
            Err(_) => return SendingFileResults::ReadingFileBytesError,
        };
        if let Some(ref mut callback) = pc.edit_each_chunk {
            callback(&mut buf);
        }
        if sender.write_bytes(&buf).await.is_err() {
            return SendingFileResults::ErrorWhileSendingBytesToClient;
        }
        offset += buf.len() as u64;
        left -= buf.len();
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
    let file = tokio_uring::fs::File::from_std(opened.file);
    let mut buffer = vec![0u8; WRITING_FILES_BUF_LEN.min(left)];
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
    let Ok(handle) = opened.file.try_clone() else {
        return SendingFileResults::ErrorWhileOpeningTheFile;
    };
    let file = std::sync::Arc::new(handle);
    let mut head_sent = false;

    loop {
        // h2 takes ownership of each chunk, so keep them small
        let want = left.min(FIRST_CHUNK * 2);
        let Ok(mut buf) = read_chunk(&file, Vec::new(), want, offset).await else {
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
        offset += buf.len() as u64;
        left -= buf.len();
        // waits for flow control capacity, so a slow client can't pile up chunks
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