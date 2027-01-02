
//! Cached `Date` header, formatted at most once per second per thread.
#[cfg(not(feature = "never_send_date_header"))]
use std::cell::RefCell;
#[cfg(not(feature = "never_send_date_header"))]
use std::time::{Duration, UNIX_EPOCH};
use water_buffer::WaterBuffer;

/// "Date: " (6) + IMF-fixdate (29) + "\r\n" (2)
#[cfg(not(feature = "never_send_date_header"))]
const LINE_LEN: usize = 37;

#[cfg(not(feature = "never_send_date_header"))]
thread_local! {
    static DATE_LINE: RefCell<(u64, [u8; LINE_LEN])> =
        const { RefCell::new((u64::MAX, [0; LINE_LEN])) };
}

/// Current Unix time in whole seconds.
#[cfg(not(feature = "never_send_date_header"))]
#[inline(always)]
fn unix_secs() -> u64 {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: timespec is plain data and the pointer is valid
        let mut ts: libc::timespec = unsafe { std::mem::zeroed() };
        unsafe { libc::clock_gettime(libc::CLOCK_REALTIME_COARSE, &mut ts) };
        ts.tv_sec as u64
    }
    #[cfg(not(target_os = "linux"))]
    {
        std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    }
}

#[cfg(not(feature = "never_send_date_header"))]
#[cold]
fn refresh(line: &mut [u8; LINE_LEN], secs: u64) {
    let date = httpdate::fmt_http_date(UNIX_EPOCH + Duration::from_secs(secs));
    line[..6].copy_from_slice(b"Date: ");
    line[6..35].copy_from_slice(date.as_bytes());
    line[35..].copy_from_slice(b"\r\n");
}

/// "HTTP/1.1 200 OK\r\n" (17) + "Date: " (6) + IMF-fixdate (29) + "\r\n" (2)
#[cfg(not(feature = "never_send_date_header"))]
const OK_AND_DATE_LEN: usize = 17 + LINE_LEN;

#[cfg(not(feature = "never_send_date_header"))]
thread_local! {
    static OK_AND_DATE: RefCell<(u64, [u8; OK_AND_DATE_LEN])> =
        const { RefCell::new((u64::MAX, [0; OK_AND_DATE_LEN])) };
}

/// Appends `HTTP/1.1 200 OK\r\nDate: ...\r\n` in a single copy (or only status line when `never_send_date_header` is enabled).
#[inline(always)]
pub(crate) fn write_ok_status_and_date(buf: &mut WaterBuffer<u8>) {
    #[cfg(feature = "never_send_date_header")]
    {
        buf.extend_from_slice(b"HTTP/1.1 200 OK\r\n");
    }
    #[cfg(not(feature = "never_send_date_header"))]
    {
        let secs = unix_secs();
        OK_AND_DATE.with(|cache| {
            let mut cache = cache.borrow_mut();
            if cache.0 != secs {
                let date = httpdate::fmt_http_date(UNIX_EPOCH + Duration::from_secs(secs));
                cache.1[..17].copy_from_slice(b"HTTP/1.1 200 OK\r\n");
                cache.1[17..23].copy_from_slice(b"Date: ");
                cache.1[23..52].copy_from_slice(date.as_bytes());
                cache.1[52..].copy_from_slice(b"\r\n");
                cache.0 = secs;
            }
            buf.extend_from_slice(&cache.1);
        });
    }
}

/// Appends `Date: ...\r\n` to the response buffer (no-op when `never_send_date_header` is enabled).
#[inline]
pub(crate) fn write_date_header(buf: &mut WaterBuffer<u8>) {
    #[cfg(not(feature = "never_send_date_header"))]
    {
        let secs = unix_secs();
        DATE_LINE.with(|cache| {
            let mut cache = cache.borrow_mut();
            if cache.0 != secs {
                refresh(&mut cache.1, secs);
                cache.0 = secs;
            }
            buf.extend_from_slice(&cache.1);
        });
    }
    #[cfg(feature = "never_send_date_header")]
    {
        let _ = buf;
    }
}

#[cfg(all(not(any(feature = "use_io_uring", feature = "use_only_http1")), not(feature = "never_send_date_header")))]
pub(crate) fn date_header_value() -> http::HeaderValue {
    thread_local! {
        static VALUE: RefCell<(u64, http::HeaderValue)> =
            RefCell::new((u64::MAX, http::HeaderValue::from_static("")));
    }
    let secs = unix_secs();
    VALUE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.0 != secs {
            let date = httpdate::fmt_http_date(UNIX_EPOCH + Duration::from_secs(secs));
            if let Ok(value) = http::HeaderValue::from_str(&date) {
                *cache = (secs, value);
            }
        }
        cache.1.clone() // cheap: shares the same bytes
    })
}