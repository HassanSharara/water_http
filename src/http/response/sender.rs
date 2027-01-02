#![allow(async_fn_in_trait)]

use std::fmt::Display;
use std::future::Future;

#[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
use bytes::Bytes;
#[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
use h2::SendStream;
#[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
use http::{HeaderName, HeaderValue, Response as H2Response, response::Builder as H2ResponseBuilder};
use integer_to_bytes::HumanInt;
use serde::de::Error;
use serde::Serialize;
#[cfg(not(feature = "use_io_uring"))]
use tokio::io::AsyncWriteExt;
use water_buffer::WaterBuffer;
use water_http_utils::request::HttpMethod;
use crate::http::{FileRSender, ResponseData};
use crate::http::date_setter::{write_date_header, write_ok_status_and_date};

#[cfg(all(not(any(feature = "use_io_uring", feature = "use_only_http1")), not(feature = "never_send_date_header")))]
use crate::http::date_setter::date_header_value;

use crate::http::status_code::{HttpStatusCode as StatusCode, HttpStatusCode};
use crate::server::connection::handle_responding;
use crate::server::errors::{ServerError, WaterErrors};
use crate::server::{ContextAccessories, Http1Context};

#[cfg(feature = "auto_encode_response")]
use crate::server::get_server_config;

#[cfg(feature = "use_io_uring")]
use crate::server::HttpStream;
#[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
use crate::server::Http2Context;

use super::send_file;

/// for providing easy access and use for sends methods
/// and providing infra structure for http protocols handling
pub trait HttpSenderTrait {
    /// for setting http status code for response
    fn send_status_code(&mut self, http_status: StatusCode);

    /// to send partial response
    fn send_data_partial(&mut self, data: ResponseData);

    /// send final response or full response
    fn send_data_as_final_response(&mut self, data: ResponseData) -> impl Future<Output=Result<(),()>>;

    /// for setting header key value to response holder
    fn set_header<K:Display, V:Display>(&mut self, key: K, value: V);

    /// for setting header with the highest efficiency
    fn set_header_ef<'h,K:Into<WaterBytes<'h>>, V:Into<WaterBytes<'h>>>(&mut self, key: K, value: V);

    fn send_json<JSON:Serialize>(&mut self, value: &JSON) -> impl Future<Output=serde_json::Result<()>>;

    /// to send [&str] as response to client
    fn send_str(&mut self, data: &'static str) -> impl Future<Output=Result<(),()>>;

    /// to send files as response to client , and it takes [FileRSender]
    fn send_file(&mut self, path: FileRSender<'_>) -> impl Future<Output = SendingFileResults>;

    /// for flushing response stream into route connection
    async fn flush(&mut self) -> Result<(),()>;

    #[cfg(not(feature = "use_tokio_send"))]
    /// for writing custom bytes to the stream
    fn write_custom_bytes(&mut self, bytes: &[u8]) -> impl Future<Output = Result<(),WaterErrors<'_>>>;
    #[cfg(feature = "use_tokio_send")]
    /// for writing custom bytes to the stream
    fn write_custom_bytes(&mut self, bytes: &[u8]) -> impl Future<Output = Result<(),WaterErrors<'_>>> + Send;

    fn extend_write_buffer(&mut self, bytes: &[u8]);
}

#[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
/// Http2 Sender for providing [HttpSenderTrait] implementations for http context that using http 2 protocol to serve connections
#[doc(hidden)]
pub struct Http2Sender<'a,'b,const H:usize,const Q:usize> {
    pub(super) context: &'a mut Http2Context<'b>,
    send_stream: Option<SendStream<Bytes>>,
    response_builder: Option<H2ResponseBuilder>,
    context_accessories: &'a mut ContextAccessories<H,Q>
}

#[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
impl<'a,'b,const H:usize,const Q:usize> Http2Sender<'a,'b,H,Q> {

    pub(crate) fn new(
        context: &'a mut Http2Context<'b>,
        context_accessories: &'a mut ContextAccessories<H,Q>
    ) -> Http2Sender<'a,'b,H,Q> {
        Http2Sender {
            context,
            send_stream: None,
            response_builder: None,
            context_accessories
        }
    }

    /// zero-copy send that respects HTTP/2 flow control
    pub(super) async fn send_bytes(&mut self, mut data: Bytes, end: bool) -> Result<(), ()> {
        let stream = self.send_stream.as_mut().ok_or(())?;
        if data.is_empty() {
            return if end { stream.send_data(data, true).map_err(|_| ()) } else { Ok(()) };
        }
        while !data.is_empty() {
            stream.reserve_capacity(data.len());
            let n = match std::future::poll_fn(|cx| stream.poll_capacity(cx)).await {
                Some(Ok(n)) => n.min(data.len()),
                _ => return Err(()),
            };
            if n > 0 {
                let part = data.split_to(n);
                let last = end && data.is_empty();
                stream.send_data(part, last).map_err(|_| ())?;
            }
        }
        Ok(())
    }

    pub(super) async fn write_headers_and_get_ready(&mut self) -> Result<(), ()> {
        if self.send_stream.is_some() {
            return Ok(());
        }
        if let Some(response_builder) = self.response_builder.take() {
            if let Ok(bb) = response_builder.body(()) {
                let sender = &mut self.context.request_batch.1;
                if let Ok(stream) = sender.send_response(bb,false) {
                    self.send_stream = Some(stream);
                    return Ok(());
                }
            }
        }
        Err(())
    }

    #[inline(always)]
    pub(super) fn is_head(&self) -> bool {
        self.context.request_batch.0.method() == http::Method::HEAD
    }

    /// sends the headers and ends the stream, with no body
    pub(super) fn end_head(&mut self) -> Result<(), ()> {
        if let Some(stream) = self.send_stream.as_mut() {
            return stream.send_data(Bytes::new(), true).map_err(|_| ());
        }
        if self.response_builder.is_none() {
            self.send_status_code(StatusCode::OK);
        }
        let response = self.response_builder.take().ok_or(())?.body(()).map_err(|_| ())?;
        self.context.request_batch.1.send_response(response, true).map(|_| ()).map_err(|_| ())
    }
}

#[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
impl<'a,'b,const H:usize,const Q:usize> HttpSenderTrait for Http2Sender<'a,'b,H,Q> {
    fn send_status_code(&mut self, http_status: StatusCode) {
        if self.response_builder.is_some() {return;}
        let response = H2Response::builder().status(http_status.status.get());
        #[cfg(not(feature = "never_send_date_header"))]
        let response = response.header(http::header::DATE, date_header_value());
        self.response_builder = Some(response);
    }

    fn extend_write_buffer(&mut self, bytes: &[u8]) {
        if let Some(send_stream) = &mut self.send_stream {
            _ = send_stream.send_data(Bytes::copy_from_slice(bytes),false);
        }
    }

    fn send_data_partial(&mut self, data: ResponseData) {
        let data = data.as_bytes().to_vec();
        if let Some(ref mut stream) = self.send_stream {
            _ = stream.send_data(Bytes::from(data),false);
        } else if let Some(response_builder) = self.response_builder.take() {
            let sender = &mut self.context.request_batch.1;
            if let Ok(mut stream) = sender.send_response(response_builder.body(()).unwrap(),false) {
                _ = stream.send_data(Bytes::from(data),false);
            }
        }
    }

    async fn send_data_as_final_response(&mut self, data: ResponseData<'_>) -> Result<(),()> {
        if self.is_head() { return self.end_head() }
        if let Some(ref mut stream) = self.send_stream {
            let data = data.as_bytes().to_vec();
            _ = stream.send_data(Bytes::from(data),true);
            return Ok(());
        }
        if self.response_builder.is_none() {
            self.send_status_code(StatusCode::OK);
        }
        if let Some(response_builder) = self.response_builder.take() {
            let data = data.as_bytes().to_vec();
            let sender = &mut self.context.request_batch.1;
            if let Ok(bb) = response_builder.body(()) {
                if let Ok(mut stream) = sender.send_response(bb,false) {
                    _ = stream.send_data(Bytes::from(data),true);
                    return Ok(());
                }
            }
        }
        Err(())
    }

    fn set_header<K: Display, V: Display>(&mut self, key: K, value: V) {
        if self.response_builder.is_none() {return;}
        if let Some(res) = self.response_builder.as_mut() {
            if let Some(headers) = res.headers_mut() {
                headers.insert(
                    HeaderName::from_bytes(format!("{key}").as_bytes()).unwrap(),
                    HeaderValue::from_bytes(format!("{value}").as_bytes()).unwrap()
                );
            }
        }
    }

    fn set_header_ef<'h,K: Into<WaterBytes<'h>>, V: Into<WaterBytes<'h>>>(&mut self, key: K, value: V) {
        if let Some(res) = self.response_builder.as_mut() {
            let mut ito = itoa::Buffer::new();
            let key = key.into();
            let value = value.into();
            if let Some(headers) = res.headers_mut() {
                headers.insert(
                    HeaderName::from_bytes(
                        if let WaterBytes::Usize(n) = key {
                            ito.format(n).as_bytes()
                        } else { key.as_bytes() }
                    ).unwrap(),
                    HeaderValue::from_bytes(
                        if let WaterBytes::Usize(n) = value {
                            ito.format(n).as_bytes()
                        } else { value.as_bytes() }
                    ).unwrap()
                );
            }
        }
    }

    async fn send_json<JSON: Serialize>(&mut self, value: &JSON) -> serde_json::Result<()> {
        self.set_header_ef("content-type","application/json");
        match serde_json::to_vec(&value) {
            Ok(data) => {
                _ = self.send_data_as_final_response(ResponseData::Slice(data.as_ref())).await;
                Ok(())
            }
            Err(e) => Err(e)
        }
    }

    async fn send_str(&mut self, data: &'static str) -> Result<(),()> {
        self.send_data_as_final_response(ResponseData::Str(data)).await
    }

    #[cfg(not(feature = "use_io_uring"))]
    async fn send_file(&mut self, pc: FileRSender<'_>) -> SendingFileResults {
        send_file::h2(self, pc).await
    }

    async fn flush(&mut self) -> Result<(), ()> {
        if self.send_stream.is_none() {
            if let Some(response_builder) = self.response_builder.take() {
                if let Ok(bb) = response_builder.body(()) {
                    let sender = &mut self.context.request_batch.1;
                    if let Ok(stream) = sender.send_response(bb,true) {
                        self.send_stream = Some(stream);
                        return Ok(());
                    }
                }
            }
        }
        Err(())
    }

    async fn write_custom_bytes(&mut self, bytes: &[u8]) -> Result<(), WaterErrors<'_>> {
        if let Some(send_stream) = &mut self.send_stream {
            if send_stream.send_data(Bytes::copy_from_slice(bytes),false).is_ok() {
                return Ok(());
            }
        }
        Err(WaterErrors::Server(ServerError::WRITING_TO_STREAM_ERROR))
    }
}

/// for sending http response to all supported protocols by the crate
pub enum HttpSender<'a,'context,const HEADERS_COUNT:usize,const QUERY_COUNT:usize> {
    H1(Http1Sender<'a,'context,HEADERS_COUNT,QUERY_COUNT>),
    #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
    H2(Http2Sender<'a,'context,HEADERS_COUNT,QUERY_COUNT>),
}

impl<'a,'context,const HEADERS_COUNT:usize,const QUERY_COUNT:usize> HttpSenderTrait
for HttpSender<'a,'context,HEADERS_COUNT,QUERY_COUNT>
{
    #[inline(always)]
    fn send_status_code(&mut self, http_status: StatusCode) {
        match self {
            HttpSender::H1(h1) => {
                if h1.is_status_written {return;}
                if let Some((checker,f)) = h1.context_accessories.initial_interceptor.take() {
                    if checker.can_apply(&http_status) {
                        h1.send_status_code(http_status);
                        f(self);
                        return;
                    }
                }
                h1.send_status_code(http_status);
            }
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            HttpSender::H2(h2) => {
                if let Some((checker,f)) = h2.context_accessories.initial_interceptor.take() {
                    if checker.can_apply(&http_status) {
                        h2.send_status_code(http_status);
                        f(self);
                        return;
                    }
                }
                h2.send_status_code(http_status);
            }
        }
    }

    #[inline(always)]
    fn send_data_partial(&mut self, data: ResponseData) {
        // self.send_status_code(HttpStatusCode::PARTIAL_CONTENT);
        match self {
            HttpSender::H1(h1) => h1.send_data_partial(data),
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            HttpSender::H2(h2) => h2.send_data_partial(data),
        }
    }

    #[inline(always)]
    async fn send_data_as_final_response(&mut self, data: ResponseData<'_>) -> Result<(),()> {
        self.send_status_code(HttpStatusCode::OK);
        match self {
            HttpSender::H1(h1) => h1.send_data_as_final_response(data).await,
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            HttpSender::H2(h2) => h2.send_data_as_final_response(data).await,
        }
    }

    #[inline(always)]
    fn set_header<K: Display, V: Display>(&mut self, key: K, value: V) {
        match self {
            HttpSender::H1(h1) => h1.set_header(key,value),
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            HttpSender::H2(h2) => h2.set_header(key,value),
        }
    }

    #[inline(always)]
    fn set_header_ef<'h,K: Into<WaterBytes<'h>>, V: Into<WaterBytes<'h>>>(&mut self, key: K, value: V) {
        match self {
            HttpSender::H1(h1) => h1.set_header_ef(key,value),
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            HttpSender::H2(h2) => h2.set_header_ef(key,value),
        }
    }

    #[inline(always)]
    async fn send_json<JSON: Serialize>(&mut self, value: &JSON) -> serde_json::Result<()> {
        self.send_status_code(HttpStatusCode::OK);
        match self {
            HttpSender::H1(h1) => h1.send_json(value).await,
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            HttpSender::H2(h2) => h2.send_json(value).await,
        }
    }

    #[inline(always)]
    async fn send_str(&mut self, data: &'static str) -> Result<(),()> {
        self.send_status_code(HttpStatusCode::OK);
        match self {
            HttpSender::H1(h1) => h1.send_str(data).await,
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            HttpSender::H2(h2) => h2.send_str(data).await,
        }
    }

    async fn send_file(&mut self, pc: FileRSender<'_>) -> SendingFileResults {
        match self {
            HttpSender::H1(h1) => h1.send_file(pc).await,
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            HttpSender::H2(h2) => h2.send_file(pc).await,
        }
    }

    #[inline(always)]
    async fn flush(&mut self) -> Result<(), ()> {
        match self {
            HttpSender::H1(h1) => h1.flush().await,
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            HttpSender::H2(h2) => h2.flush().await,
        }
    }

    #[inline(always)]
    async fn write_custom_bytes(&mut self, bytes: &[u8]) -> Result<(), WaterErrors<'_>> {
        match self {
            HttpSender::H1(h1) => h1.write_custom_bytes(bytes).await,
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            HttpSender::H2(h2) => h2.write_custom_bytes(bytes).await,
        }
    }

    #[inline(always)]
    fn extend_write_buffer(&mut self, bytes: &[u8]) {
        match self {
            HttpSender::H1(h1) => h1.extend_write_buffer(bytes),
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            HttpSender::H2(h2) => h2.extend_write_buffer(bytes),
        }
    }
}

/// Http1 Sender for providing [HttpSenderTrait] implementations for http context that using http 1 protocol to serve connections
#[doc(hidden)]
pub struct Http1Sender<'a,'context,const HEADERS_COUNT:usize,const QUERY_COUNT:usize> {
    pub context: &'a mut Http1Context<'context,HEADERS_COUNT,QUERY_COUNT>,
    is_status_written: bool,
    pub(crate) context_accessories: &'a mut ContextAccessories<HEADERS_COUNT,QUERY_COUNT>
}

impl<'a,'context,const HEADERS_COUNT:usize,const QUERY_COUNT:usize>
Http1Sender<'a,'context,HEADERS_COUNT,QUERY_COUNT> {
    pub(crate) fn new(
        context: &'a mut Http1Context<'context,HEADERS_COUNT,QUERY_COUNT>,
        context_accessories: &'a mut ContextAccessories<HEADERS_COUNT,QUERY_COUNT>
    ) -> Http1Sender<'a,'context,HEADERS_COUNT,QUERY_COUNT> {
        Http1Sender {
            context,
            is_status_written: false,
            context_accessories
        }
    }

    pub(crate) async fn write_bytes(&mut self, bytes: &[u8]) -> Result<(),()> {
        #[cfg(feature = "use_io_uring")]
        {
            match self.context.stream {
                #[cfg(feature = "support_tls")]
                HttpStream::AsyncSecure(s) => {
                    return s.write_all_slice(bytes).await.map_err(|_| ());
                }
                HttpStream::Async(s) => {
                    let bs = water_buffer::helper::BytesSliceWrapper::new(bytes);
                    let (r,_) = s.write_all(bs).await;
                    if r.is_err() {return Err(())}
                    return Ok(())
                }
            }
        }
        #[cfg(not(feature = "use_io_uring"))]
        {
            if self.context.stream.write_all(bytes).await.is_err() {
                return Err(());
            }
            match self.context.stream.flush().await {
                Ok(_) => Ok(()),
                Err(_) => Err(())
            }
        }
    }
}

impl<'a,'context,const HEADERS_COUNT:usize,const QUERY_COUNT:usize> HttpSenderTrait for
Http1Sender<'a,'context,HEADERS_COUNT,QUERY_COUNT> {

    #[inline(always)]
    fn extend_write_buffer(&mut self, bytes: &[u8]) {
        self.context.response_buffer.extend_from_slice(bytes);
    }

    #[inline(always)]
    fn send_status_code(&mut self, http_status: StatusCode) {
        if self.is_status_written {return}
        let buf = &mut self.context.response_buffer;
        let v = http_status.status.get();
        if v == 200 {
            write_ok_status_and_date(buf);
            self.is_status_written = true;
            return;
        }
        buf.extend_from_slice(b"HTTP/1.1 ");
        #[cfg(not(feature = "use_io_uring"))]
        {
            v.put_into(*buf);
        }
        #[cfg(feature = "use_io_uring")]
        {
            v.put_into(buf);
        }
        buf.extend_from_slice(b" ");
        buf.extend_from_slice(http_status.label.as_bytes());
        buf.extend_from_slice(b"\r\n");
        write_date_header(buf);
        self.is_status_written = true;
    }

    #[inline]
    fn send_data_partial(&mut self, data: ResponseData) {
        let bytes = data.as_bytes();
        self.context.response_buffer.extend_from_slice(b"\r\n");
        self.context.response_buffer.extend_from_slice(bytes);
    }

    #[inline]
    async fn send_data_as_final_response(&mut self, data: ResponseData<'_>) -> Result<(),()> {


        #[cfg(feature = "auto_encode_response")]
            let ref en_configurations = get_server_config().responding_encoding_configurations;

        let data = data.as_bytes();
        let len = data.len();

        #[cfg(feature = "auto_encode_response")]
        if en_configurations.is_not_none() && data.len() >= en_configurations.threshold_for_encoding_response {
            let accept_encoding = self.context
                .request.headers().get_as_str("Accept-Encoding");
            if let Some(accept_encoding) = accept_encoding {
                let encoder = en_configurations.encode(
                    accept_encoding.into(),
                    data
                ).await;
                if let Some(encoder) = encoder {
                    self.set_header_ef("Content-Encoding",encoder.logic);
                    let data = encoder.data;
                    self.context.response_buffer.extend_from_slice(format!("Content-Length: {}\r\n\r\n",data.len()).as_bytes());
                    if self.context.request.method_kind() != HttpMethod::Head {
                        self.context.response_buffer.extend_from_slice(data.as_ref());
                    }
                    return Ok(())
                }
            }
        }
        let mut itoa_buf = itoa::Buffer::new();
        let len_bytes = itoa_buf.format(len).as_bytes();
        let is_head = self.context.request.method_kind() == HttpMethod::Head;
        let body_len = if is_head { 0 } else { data.len() };
        let total = 16 + len_bytes.len() + 4 + body_len;
        let buf = &mut self.context.response_buffer;
        buf.reserve(total);
        unsafe {
            let p = buf.chunk_mut().as_mut_ptr();
            std::ptr::copy_nonoverlapping(b"Content-Length: ".as_ptr(), p, 16);
            std::ptr::copy_nonoverlapping(len_bytes.as_ptr(), p.add(16), len_bytes.len());
            std::ptr::copy_nonoverlapping(b"\r\n\r\n".as_ptr(), p.add(16 + len_bytes.len()), 4);
            if body_len > 0 {
                std::ptr::copy_nonoverlapping(
                    data.as_ptr(),
                    p.add(16 + len_bytes.len() + 4),
                    body_len,
                );
            }
        }
        buf.advance_mut(total);
        Ok(())
    }

    #[inline(always)]
    fn set_header<K:Display, V:Display>(&mut self, key: K, value: V) {
        if !self.is_status_written { self.send_status_code(StatusCode::OK);}
        struct BufFmt<'b>(&'b mut WaterBuffer<u8>);
        impl std::fmt::Write for BufFmt<'_> {
            #[inline(always)]
            fn write_str(&mut self, s: &str) -> std::fmt::Result {
                self.0.extend_from_slice(s.as_bytes());
                Ok(())
            }
        }
        let mut w = BufFmt(&mut self.context.response_buffer);
        let _ = std::fmt::Write::write_fmt(&mut w, format_args!("{key}: {value}\r\n"));
    }

    #[inline(always)]
    fn set_header_ef<'h,K: Into<WaterBytes<'h>>, V: Into<WaterBytes<'h>>>(&mut self, key: K, value: V) {
        if !self.is_status_written {
            #[cfg(not(feature = "use_io_uring"))]
            write_ok_status_and_date(self.context.response_buffer);
            #[cfg(feature = "use_io_uring")]
            write_ok_status_and_date(&mut self.context.response_buffer);
            self.is_status_written = true;
        }
        let key_bytes = key.into();
        let value_bytes = value.into();
        let buf = &mut self.context.response_buffer;
        let mut key_itoa = std::mem::MaybeUninit::<itoa::Buffer>::uninit();
        let mut val_itoa = std::mem::MaybeUninit::<itoa::Buffer>::uninit();
        let kb = match &key_bytes {
            WaterBytes::Usize(u) => key_itoa.write(itoa::Buffer::new()).format(*u).as_bytes(),
            other => other.as_bytes(),
        };
        let vb = match &value_bytes {
            WaterBytes::Usize(v) => val_itoa.write(itoa::Buffer::new()).format(*v).as_bytes(),
            other => other.as_bytes(),
        };
        let klen = kb.len();
        let vlen = vb.len();
        let total = klen + 2 + vlen + 2;
        buf.reserve(total);
        let dst = buf.chunk_mut();
        unsafe {
            let p = dst.as_mut_ptr();
            std::ptr::copy_nonoverlapping(kb.as_ptr(), p, klen);
            *p.add(klen) = b':';
            *p.add(klen + 1) = b' ';
            std::ptr::copy_nonoverlapping(vb.as_ptr(), p.add(klen + 2), vlen);
            *p.add(klen + 2 + vlen) = b'\r';
            *p.add(klen + 2 + vlen + 1) = b'\n';
        }
        buf.advance_mut(total);
    }

    #[inline(always)]
    async fn send_json<JSON: Serialize>(&mut self, value: &JSON) -> serde_json::Result<()> {
        thread_local! {
            static JSON_BUF: std::cell::RefCell<Vec<u8>> = std::cell::RefCell::new(Vec::with_capacity(4096));
        }
        self.set_header_ef("content-type", "application/json");
        let serialized = JSON_BUF.with(|cell| {
            let mut buf = cell.borrow_mut();
            buf.clear();
            serde_json::to_writer(&mut *buf, value)?;
            // If `send_data_as_final_response` doesn't `.await` (standard non-`auto_encode_response`),
            // we could write directly; taking/restoring keeps it safe across any `.await`.
            Ok::<Vec<u8>, serde_json::Error>(std::mem::take(&mut *buf))
        })?;
        let res = self
            .send_data_as_final_response(ResponseData::Slice(serialized.as_slice()))
            .await;
        if serialized.capacity() <= 256 * 1024 {
            JSON_BUF.with(|cell| {
                let mut slot = cell.borrow_mut();
                if slot.capacity() < serialized.capacity() {
                    *slot = serialized;
                }
            });
        }
        if res.is_ok() {
            return Ok(());
        }
        Err(serde_json::Error::custom("fail"))
    }

    #[inline(always)]
    async fn send_str(&mut self, data: &'static str) -> Result<(),()> {
        self.send_status_code(StatusCode::OK);
        self.send_data_as_final_response(ResponseData::Str(data)).await
    }

    /// covers both Tokio and io_uring, see send_file.rs
    async fn send_file(&mut self, pc: FileRSender<'_>) -> SendingFileResults {
        send_file::h1(self, pc).await
    }

    // your io_uring flush is commented out, and the trait requires it
    #[inline(always)]
    #[cfg(feature = "use_io_uring")]
    async fn flush(&mut self) -> Result<(), ()> {
        if handle_responding(unsafe { self.context.response_buffer.unsafe_clone() }, self.context.stream).await.is_err() {
            return Err(());
        }
        Ok(())
    }

    #[inline(always)]
    #[cfg(not(feature = "use_io_uring"))]
    async fn flush(&mut self) -> Result<(),()> {
        if handle_responding(self.context.response_buffer,self.context.stream).await.is_err() {
            return Err(())
        }
        Ok(())
    }

    #[inline(always)]
    #[cfg(feature = "use_io_uring")]
    async fn write_custom_bytes(&mut self, bytes: &[u8]) -> Result<(), WaterErrors<'_>> {
        self.context.response_buffer.extend_from_slice(bytes);
        if handle_responding(unsafe{self.context.response_buffer.unsafe_clone()},self.context.stream).await.is_err() {
            return Err(WaterErrors::Server(ServerError::WRITING_TO_STREAM_ERROR))
        }
        Ok(())
    }

    #[cfg(not(feature = "use_io_uring"))]
    #[inline(always)]
    async fn write_custom_bytes(&mut self, bytes: &[u8]) -> Result<(), WaterErrors<'_>> {
        self.context.response_buffer.extend_from_slice(bytes);
        if handle_responding(self.context.response_buffer,self.context.stream).await.is_err() {
            return Err(WaterErrors::Server(ServerError::WRITING_TO_STREAM_ERROR))
        }
        Ok(())
    }
}

/// defining sending file behavior
#[derive(Debug)]
pub enum SendingFileResults {
    /// if file path is not real file
    FileNotFound,
    /// error while reading file data
    ReadingFileBytesError,
    /// error while opening an existing file
    ErrorWhileOpeningTheFile,
    /// error while sending file data bytes to the client
    ErrorWhileSendingBytesToClient,
    /// when incoming request is not correct
    RangesNotSatisfied,
    /// when sending file successfully to the client
    Success
}

impl SendingFileResults {
    /// when sending file completed successfully
    pub fn is_success(&self) -> bool {
        matches!(self, SendingFileResults::Success)
    }
}

/// for constructing efficient bytes injector
pub enum WaterBytes<'a> {
    Str(&'static str),
    StringSlice(&'a str),
    Slice(&'a [u8]),
    String(String),
    Usize(usize),
    Vec(Vec<u8>),
    None
}

impl<'a> WaterBytes<'a> {
    /// convert any type of supported data to &[u8]
    pub fn as_bytes(&self) -> &'_ [u8] {
        match self {
            WaterBytes::Str(s) => s.as_bytes(),
            WaterBytes::Slice(s) => s,
            WaterBytes::String(s) => s.as_bytes(),
            WaterBytes::StringSlice(a) => a.as_bytes(),
            WaterBytes::Vec(r) => r.as_slice(),
            _ => panic!("can not convert to bytes")
        }
    }

    /// for pushing to buffer
    #[inline(always)]
    pub fn push_to(&self, buf: &mut WaterBuffer<u8>) {
        if let WaterBytes::Usize(u) = self {
            u.put_into(buf);
            return
        }
        buf.extend_from_slice(self.as_bytes());
    }
}

impl<'a> Into<WaterBytes<'a>> for &'a [u8] {
    fn into(self) -> WaterBytes<'a> {
        WaterBytes::Slice(self)
    }
}

impl<'a> Into<WaterBytes<'a>> for () {
    fn into(self) -> WaterBytes<'a> {
        WaterBytes::None
    }
}

impl<'a> Into<WaterBytes<'a>> for usize {
    fn into(self) -> WaterBytes<'a> {
        WaterBytes::Usize(self)
    }
}

impl Into<WaterBytes<'_>> for Vec<u8> {
    fn into(self) -> WaterBytes<'static> {
        WaterBytes::Vec(self)
    }
}

impl<'a> Into<WaterBytes<'a>> for &'a String {
    fn into(self) -> WaterBytes<'a> {
        WaterBytes::StringSlice(self)
    }
}

impl<'a> Into<WaterBytes<'a>> for String {
    fn into(self) -> WaterBytes<'a> {
        WaterBytes::String(self)
    }
}

impl Into<WaterBytes<'_>> for &'static str {
    fn into(self) -> WaterBytes<'static> {
        WaterBytes::Str(self)
    }
}


// #![allow(async_fn_in_trait)]
//
// #[cfg(feature = "encode_files")]
// use std::borrow::Cow;
// use std::fmt::Display;
// use std::future::Future;
//
// #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
// use bytes::Bytes;
// #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
// use bytes::BytesMut;
// #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
// use h2::SendStream;
// #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
// use http::{HeaderName, HeaderValue, Response as H2Response, response::Builder as H2ResponseBuilder};
// use integer_to_bytes::HumanInt;
// use serde::de::Error;
// use serde::Serialize;
// #[cfg(not(feature = "use_io_uring"))]
// use tokio::io::{AsyncWriteExt,AsyncReadExt};
// use water_buffer::WaterBuffer;
// use water_http_utils::request::HttpMethod;
// use crate::http::{FileRSender, ResponseData};
// use crate::http::date_setter::{write_date_header, write_ok_status_and_date};
//
// #[cfg(not(any(feature = "use_io_uring",feature = "use_only_http1")))]
// use crate::http::date_setter::date_header_value;
//
// use crate::http::status_code::{HttpStatusCode as StatusCode, HttpStatusCode};
// use crate::server::connection::handle_responding;
// use crate::server::errors::{ServerError, WaterErrors};
// use crate::server::{ContextAccessories, Http1Context, WRITING_FILES_BUF_LEN};
// #[cfg(feature = "encode_files")]
// use crate::server::encoding::{EncodingConfigurations,EncodingLogic};
//
// #[cfg(feature = "auto_encode_response")]
// use crate::server::get_server_config;
//
// #[cfg(feature = "use_io_uring")]
// use crate::server::HttpStream;
// #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
// use crate::server::Http2Context;
//
//
// use super::send_file::*;
//
//
// #[cfg(feature = "encode_files")]
// const MIN_ENCODE_SIZE: usize = 1024;
// #[cfg(feature = "encode_files")]
// const MAX_ENCODE_SIZE: usize = 2 * 1024 * 1024;
//
// /// only text-like files within the size limits are compressed
// #[cfg(feature = "encode_files")]
// fn should_encode(size: usize, user_min: usize, content_type: Option<&str>) -> bool {
//     is_compressible(content_type) && size >= user_min.max(MIN_ENCODE_SIZE) && size <= MAX_ENCODE_SIZE
// }
//
// /// bodies up to this size are read in one go, with no blocking-pool round trips
// const INLINE_LIMIT: usize = 64 * 1024;
//
// thread_local! {
//     static SCRATCH: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
// }
//
// struct Opened<'p> {
//     file: std::fs::File, // already positioned at `start`
//     content_type: Option<&'p str>,
//     file_size: usize,    // size of the representation being sent
//     start: usize,
//     len: usize,
//     encoding: Option<&'static str>,
//     vary: bool,
// }
//
// fn is_compressible(content_type: Option<&str>) -> bool {
//     let Some(ct) = content_type else { return false };
//     ct.starts_with("text/")
//         || ["application/json", "application/javascript", "application/xml",
//         "application/xhtml+xml", "application/manifest+json", "image/svg+xml"]
//         .iter()
//         .any(|t| ct.starts_with(t))
// }
//
// fn accepts(header: &str, name: &str) -> bool {
//     header.split(',').any(|item| {
//         let mut parts = item.split(';');
//         let matches = parts.next().is_some_and(|n| n.trim().eq_ignore_ascii_case(name));
//         matches && !parts.any(|p| {
//             p.trim().strip_prefix("q=").and_then(|q| q.parse::<f32>().ok()) == Some(0.0)
//         })
//     })
// }
//
// fn open_regular(path: &std::path::Path) -> Option<(std::fs::File, usize)> {
//     let file = std::fs::File::open(path).ok()?;
//     let meta = file.metadata().ok()?;
//     meta.is_file().then(|| (file, meta.len() as usize))
// }
//
// /// Opens the file (or its .br / .gz sibling) and resolves the range.
// /// Nothing is written to the response here, so errors leave it untouched.
// /// Uses blocking std calls: fast on local disk, not suited to network filesystems.
// fn open_for_sending<'p>(
//     path: &'p std::path::Path,
//     range: Option<(Option<usize>, Option<usize>)>,
//     may_encode: bool,
//     accept_encoding: Option<&str>,
//     default_chunk: usize,
// ) -> Result<Opened<'p>, SendingFileResults> {
//     use std::io::Seek;
//
//     if path.file_name().is_none() {
//         return Err(SendingFileResults::FileNotFound);
//     }
//     let content_type = crate::util::content_type_from_file_path(&path);
//     let vary = may_encode && range.is_none() && is_compressible(content_type);
//
//     let mut encoding = None;
//     let mut found = None;
//     if vary {
//         if let Some(accept) = accept_encoding {
//             for (name, suffix) in [("br", ".br"), ("gzip", ".gz")] {
//                 if !accepts(accept, name) {
//                     continue;
//                 }
//                 let mut candidate = path.as_os_str().to_owned();
//                 candidate.push(suffix);
//                 if let Some(hit) = open_regular(candidate.as_ref()) {
//                     found = Some(hit);
//                     encoding = Some(name);
//                     break;
//                 }
//             }
//         }
//     }
//
//     let (mut file, file_size) = match found.or_else(|| open_regular(path)) {
//         Some(hit) => hit,
//         None => return Err(SendingFileResults::ErrorWhileOpeningTheFile),
//     };
//
//     let (start, end) = match range {
//         None => (0, file_size),
//         Some((from, to)) => {
//             let start = from.unwrap_or(0);
//             if start >= file_size {
//                 return Err(SendingFileResults::RangesNotSatisfied);
//             }
//             let fallback = start.saturating_add(default_chunk);
//             let mut end = to.unwrap_or(fallback);
//             if end < start {
//                 end = fallback;
//             }
//             let end = end.min(file_size);
//             if end == start {
//                 return Err(SendingFileResults::RangesNotSatisfied);
//             }
//             (start, end)
//         }
//     };
//
//     if start > 0 && file.seek(std::io::SeekFrom::Start(start as u64)).is_err() {
//         return Err(SendingFileResults::RangesNotSatisfied);
//     }
//
//     Ok(Opened { file, content_type, file_size, start, len: end - start, encoding, vary })
// }
//
// fn write_file_head<S: HttpSenderTrait>(
//     sender: &mut S,
//     opened: &Opened<'_>,
//     disposition: Option<&String>,
// ) {
//     let partial = opened.len != opened.file_size;
//     sender.send_status_code(if partial {
//         HttpStatusCode::PARTIAL_CONTENT
//     } else {
//         HttpStatusCode::OK
//     });
//
//     let content_type = opened.content_type.unwrap_or("application/octet-stream");
//     sender.set_header_ef("Content-Type", content_type.as_bytes());
//
//     if let Some(d) = disposition {
//         sender.set_header_ef("Content-Disposition", d);
//     }
//     if let Some(encoding) = opened.encoding {
//         sender.set_header_ef("Content-Encoding", encoding);
//     }
//     if opened.vary {
//         sender.set_header_ef("Vary", "Accept-Encoding");
//     }
//     if partial {
//         let last = opened.start + opened.len - 1;
//         sender.set_header("Content-Range",
//                           format_args!("bytes {}-{}/{}", opened.start, last, opened.file_size));
//     }
//     sender.set_header_ef("Content-Length", opened.len);
// }
//
// /// reads a small body into a reused per-thread buffer
// fn read_small(file: &mut std::fs::File, len: usize) -> std::io::Result<Vec<u8>> {
//     use std::io::Read;
//     let mut buf = SCRATCH.with(|s| std::mem::take(&mut *s.borrow_mut()));
//     buf.resize(len, 0);
//     file.read_exact(&mut buf)?;
//     Ok(buf)
// }
//
// fn give_back(buf: Vec<u8>) {
//     SCRATCH.with(|s| *s.borrow_mut() = buf);
// }
//
// /// for providing easy access and use for sends methods
// /// and providing infra structure for http protocols handling
// pub trait HttpSenderTrait {
//     /// for setting http status code for response
//     fn send_status_code(&mut self, http_status: StatusCode);
//
//     /// to send partial response
//     fn send_data_partial(&mut self, data: ResponseData);
//
//     /// send final response or full response
//     fn send_data_as_final_response(&mut self, data: ResponseData) -> impl Future<Output=Result<(),()>>;
//
//     /// for setting header key value to response holder
//     fn set_header<K:Display, V:Display>(&mut self, key: K, value: V);
//
//     /// for setting header with the highest efficiency
//     fn set_header_ef<'h,K:Into<WaterBytes<'h>>, V:Into<WaterBytes<'h>>>(&mut self, key: K, value: V);
//
//     fn send_json<JSON:Serialize>(&mut self, value: &JSON) -> impl Future<Output=serde_json::Result<()>>;
//
//     /// to send [&str] as response to client
//     fn send_str(&mut self, data: &'static str) -> impl Future<Output=Result<(),()>>;
//
//     /// to send files as response to client , and it takes [FileRSender]
//     fn send_file(&mut self, path: FileRSender<'_>) -> impl Future<Output = SendingFileResults>;
//
//     /// for flushing response stream into route connection
//     async fn flush(&mut self) -> Result<(),()>;
//
//     #[cfg(not(feature = "use_tokio_send"))]
//     /// for writing custom bytes to the stream
//     fn write_custom_bytes(&mut self, bytes: &[u8]) -> impl Future<Output = Result<(),WaterErrors<'_>>>;
//     #[cfg(feature = "use_tokio_send")]
//     /// for writing custom bytes to the stream
//     fn write_custom_bytes(&mut self, bytes: &[u8]) -> impl Future<Output = Result<(),WaterErrors<'_>>> + Send;
//
//     fn extend_write_buffer(&mut self, bytes: &[u8]);
// }
//
// #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
// /// Http2 Sender for providing [HttpSenderTrait] implementations for http context that using http 2 protocol to serve connections
// #[doc(hidden)]
// pub struct Http2Sender<'a,'b,const H:usize,const Q:usize> {
//     context: &'a mut Http2Context<'b>,
//     send_stream: Option<SendStream<Bytes>>,
//     response_builder: Option<H2ResponseBuilder>,
//     context_accessories: &'a mut ContextAccessories<H,Q>
// }
//
// #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
// impl<'a,'b,const H:usize,const Q:usize> Http2Sender<'a,'b,H,Q> {
//
//     pub(crate) fn new(
//         context: &'a mut Http2Context<'b>,
//         context_accessories: &'a mut ContextAccessories<H,Q>
//     ) -> Http2Sender<'a,'b,H,Q> {
//         Http2Sender {
//             context,
//             send_stream: None,
//             response_builder: None,
//             context_accessories
//         }
//     }
//
//     /// zero-copy send that respects HTTP/2 flow control
//     async fn send_bytes(&mut self, mut data: Bytes, end: bool) -> Result<(), ()> {
//         let stream = self.send_stream.as_mut().ok_or(())?;
//         if data.is_empty() {
//             return if end { stream.send_data(data, true).map_err(|_| ()) } else { Ok(()) };
//         }
//         while !data.is_empty() {
//             stream.reserve_capacity(data.len());
//             let n = match std::future::poll_fn(|cx| stream.poll_capacity(cx)).await {
//                 Some(Ok(n)) => n.min(data.len()),
//                 _ => return Err(()),
//             };
//             if n > 0 {
//                 let part = data.split_to(n);
//                 let last = end && data.is_empty();
//                 stream.send_data(part, last).map_err(|_| ())?;
//             }
//         }
//         Ok(())
//     }
//
//     async fn write_headers_and_get_ready(&mut self) -> Result<(), ()> {
//         if self.send_stream.is_some() {
//             return Ok(());
//         }
//         if let Some(response_builder) = self.response_builder.take() {
//             if let Ok(bb) = response_builder.body(()) {
//                 let sender = &mut self.context.request_batch.1;
//                 if let Ok(stream) = sender.send_response(bb,false) {
//                     self.send_stream = Some(stream);
//                     return Ok(());
//                 }
//             }
//         }
//         Err(())
//     }
//
//     #[inline(always)]
//     fn is_head(&self) -> bool {
//         self.context.request_batch.0.method() == http::Method::HEAD
//     }
//
//     /// sends the headers and ends the stream, with no body
//     fn end_head(&mut self) -> Result<(), ()> {
//         if let Some(stream) = self.send_stream.as_mut() {
//             return stream.send_data(Bytes::new(), true).map_err(|_| ());
//         }
//         if self.response_builder.is_none() {
//             self.send_status_code(StatusCode::OK);
//         }
//         let response = self.response_builder.take().ok_or(())?.body(()).map_err(|_| ())?;
//         self.context.request_batch.1.send_response(response, true).map(|_| ()).map_err(|_| ())
//     }
// }
//
// #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
// impl<'a,'b,const H:usize,const Q:usize> HttpSenderTrait for Http2Sender<'a,'b,H,Q> {
//     fn send_status_code(&mut self, http_status: StatusCode) {
//         if self.response_builder.is_some() {return;}
//         let response = H2Response::builder().status(http_status.status.get())
//             .header(http::header::DATE, date_header_value());
//         self.response_builder = Some(response);
//     }
//
//     fn extend_write_buffer(&mut self, bytes: &[u8]) {
//         if let Some(send_stream) = &mut self.send_stream {
//             _ = send_stream.send_data(Bytes::copy_from_slice(bytes),false);
//         }
//     }
//
//     fn send_data_partial(&mut self, data: ResponseData) {
//         let data = data.as_bytes().to_vec();
//         if let Some(ref mut stream) = self.send_stream {
//             _ = stream.send_data(Bytes::from(data),false);
//         } else if let Some(response_builder) = self.response_builder.take() {
//             let sender = &mut self.context.request_batch.1;
//             if let Ok(mut stream) = sender.send_response(response_builder.body(()).unwrap(),false) {
//                 _ = stream.send_data(Bytes::from(data),false);
//             }
//         }
//     }
//
//     async fn send_data_as_final_response(&mut self, data: ResponseData<'_>) -> Result<(),()> {
//         if self.is_head() { return self.end_head() }
//         if let Some(ref mut stream) = self.send_stream {
//             let data = data.as_bytes().to_vec();
//             _ = stream.send_data(Bytes::from(data),true);
//             return Ok(());
//         }
//         if self.response_builder.is_none() {
//             self.send_status_code(StatusCode::OK);
//         }
//         if let Some(response_builder) = self.response_builder.take() {
//             let data = data.as_bytes().to_vec();
//             let sender = &mut self.context.request_batch.1;
//             if let Ok(bb) = response_builder.body(()) {
//                 if let Ok(mut stream) = sender.send_response(bb,false) {
//                     _ = stream.send_data(Bytes::from(data),true);
//                     return Ok(());
//                 }
//             }
//         }
//         Err(())
//     }
//
//     fn set_header<K: Display, V: Display>(&mut self, key: K, value: V) {
//         if self.response_builder.is_none() {return;}
//         if let Some(res) = self.response_builder.as_mut() {
//             if let Some(headers) = res.headers_mut() {
//                 headers.insert(
//                     HeaderName::from_bytes(format!("{key}").as_bytes()).unwrap(),
//                     HeaderValue::from_bytes(format!("{value}").as_bytes()).unwrap()
//                 );
//             }
//         }
//     }
//
//     fn set_header_ef<'h,K: Into<WaterBytes<'h>>, V: Into<WaterBytes<'h>>>(&mut self, key: K, value: V) {
//         if let Some(res) = self.response_builder.as_mut() {
//             let mut ito = itoa::Buffer::new();
//             let key = key.into();
//             let value = value.into();
//             if let Some(headers) = res.headers_mut() {
//                 headers.insert(
//                     HeaderName::from_bytes(
//                         if let WaterBytes::Usize(n) = key {
//                             ito.format(n).as_bytes()
//                         } else { key.as_bytes() }
//                     ).unwrap(),
//                     HeaderValue::from_bytes(
//                         if let WaterBytes::Usize(n) = value {
//                             ito.format(n).as_bytes()
//                         } else { value.as_bytes() }
//                     ).unwrap()
//                 );
//             }
//         }
//     }
//
//     async fn send_json<JSON: Serialize>(&mut self, value: &JSON) -> serde_json::Result<()> {
//         self.set_header_ef("content-type","application/json");
//         match serde_json::to_vec(&value) {
//             Ok(data) => {
//                 _ = self.send_data_as_final_response(ResponseData::Slice(data.as_ref())).await;
//                 Ok(())
//             }
//             Err(e) => Err(e)
//         }
//     }
//
//     async fn send_str(&mut self, data: &'static str) -> Result<(),()> {
//         self.send_data_as_final_response(ResponseData::Str(data)).await
//     }
//
//     #[cfg(not(feature = "use_io_uring"))]
//     async fn send_file(&mut self, mut pc: FileRSender<'_>) -> SendingFileResults {
//         let may_encode = pc.edit_each_chunk.is_none();
//         let opened = {
//             let accept = self.context.get_from_headers_as_str("Accept-Encoding");
//             open_for_sending(pc.path, pc.range, may_encode, accept.as_deref(),
//                              pc.buffer_size_for_reading_from_file_and_writing_to_stream)
//         };
//         let mut opened = match opened {
//             Ok(o) => o,
//             Err(e) => return e,
//         };
//
//         #[cfg(feature = "encode_files")]
//         if opened.encoding.is_none() && pc.range.is_none() && may_encode
//             && should_encode(opened.file_size, pc.file_size_should_encoded, opened.content_type)
//         {
//             if let Some(ae) = self.context.get_from_headers_as_str("Accept-Encoding") {
//                 let Ok(bytes) = tokio::fs::read(pc.path).await else {
//                     return SendingFileResults::ReadingFileBytesError;
//                 };
//                 let mut conf = EncodingConfigurations::default();
//                 conf.set_logic(EncodingLogic::All);
//                 if let Some(encoded) = conf.encode(Cow::Borrowed(ae), &bytes).await {
//                     let body = Bytes::copy_from_slice(encoded.data.as_ref());
//                     self.send_status_code(HttpStatusCode::OK);
//                     let ct = opened.content_type.unwrap_or("application/octet-stream");
//                     self.set_header_ef("Content-Type", ct.as_bytes());
//                     if let Some(d) = pc.content_disposition.as_ref() {
//                         self.set_header_ef("Content-Disposition", d);
//                     }
//                     self.set_header_ef("Content-Encoding", encoded.logic);
//                     self.set_header_ef("Vary", "Accept-Encoding");
//                     self.set_header_ef("Content-Length", body.len());
//                     if self.write_headers_and_get_ready().await.is_err()
//                         || self.send_bytes(body, true).await.is_err()
//                     {
//                         return SendingFileResults::ErrorWhileSendingBytesToClient;
//                     }
//                     return SendingFileResults::Success;
//                 }
//             }
//         }
//
//         let mut to_send = opened.len;
//
//         if to_send <= INLINE_LIMIT {
//             use std::io::Read;
//             let mut body = vec![0u8; to_send];
//             if opened.file.read_exact(&mut body).is_err() {
//                 return SendingFileResults::ReadingFileBytesError;
//             }
//             if let Some(ref mut callback) = pc.edit_each_chunk {
//                 callback(&mut body);
//             }
//             write_file_head(self, &opened, pc.content_disposition.as_ref());
//             if self.write_headers_and_get_ready().await.is_err()
//                 || self.send_bytes(body.into(), true).await.is_err()
//             {
//                 return SendingFileResults::ErrorWhileSendingBytesToClient;
//             }
//             return SendingFileResults::Success;
//         }
//
//         write_file_head(self, &opened, pc.content_disposition.as_ref());
//         if self.write_headers_and_get_ready().await.is_err() {
//             return SendingFileResults::ErrorWhileSendingBytesToClient;
//         }
//
//         let mut reader = tokio::fs::File::from_std(opened.file).take(to_send as u64);
//         let mut buffer = BytesMut::new();
//         while to_send > 0 {
//             buffer.reserve(to_send.min(WRITING_FILES_BUF_LEN));
//             let size = match reader.read_buf(&mut buffer).await {
//                 Ok(0) | Err(_) => return SendingFileResults::ReadingFileBytesError,
//                 Ok(n) => n,
//             };
//             if let Some(ref mut callback) = pc.edit_each_chunk {
//                 callback(&mut buffer[..]);
//             }
//             to_send -= size;
//             let chunk = buffer.split().freeze();
//             if self.send_bytes(chunk, to_send == 0).await.is_err() {
//                 return SendingFileResults::ErrorWhileSendingBytesToClient;
//             }
//         }
//         SendingFileResults::Success
//     }
//
//     async fn flush(&mut self) -> Result<(), ()> {
//         if self.send_stream.is_none() {
//             if let Some(response_builder) = self.response_builder.take() {
//                 if let Ok(bb) = response_builder.body(()) {
//                     let sender = &mut self.context.request_batch.1;
//                     if let Ok(stream) = sender.send_response(bb,true) {
//                         self.send_stream = Some(stream);
//                         return Ok(());
//                     }
//                 }
//             }
//         }
//         Err(())
//     }
//
//     async fn write_custom_bytes(&mut self, bytes: &[u8]) -> Result<(), WaterErrors<'_>> {
//         if let Some(send_stream) = &mut self.send_stream {
//             if send_stream.send_data(Bytes::copy_from_slice(bytes),false).is_ok() {
//                 return Ok(());
//             }
//         }
//         Err(WaterErrors::Server(ServerError::WRITING_TO_STREAM_ERROR))
//     }
// }
//
// /// for sending http response to all supported protocols by the crate
// pub enum HttpSender<'a,'context,const HEADERS_COUNT:usize,const QUERY_COUNT:usize> {
//     H1(Http1Sender<'a,'context,HEADERS_COUNT,QUERY_COUNT>),
//     #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
//     H2(Http2Sender<'a,'context,HEADERS_COUNT,QUERY_COUNT>),
// }
//
// impl<'a,'context,const HEADERS_COUNT:usize,const QUERY_COUNT:usize> HttpSenderTrait
// for HttpSender<'a,'context,HEADERS_COUNT,QUERY_COUNT>
// {
//     #[inline(always)]
//     fn send_status_code(&mut self, http_status: StatusCode) {
//         match self {
//             HttpSender::H1(h1) => {
//                 if h1.is_status_written {return;}
//                 if let Some((checker,f)) = h1.context_accessories.initial_interceptor.take() {
//                     if checker.can_apply(&http_status) {
//                         h1.send_status_code(http_status);
//                         f(self);
//                         return;
//                     }
//                 }
//                 h1.send_status_code(http_status);
//             }
//             #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
//             HttpSender::H2(h2) => {
//                 if let Some((checker,f)) = h2.context_accessories.initial_interceptor.take() {
//                     if checker.can_apply(&http_status) {
//                         h2.send_status_code(http_status);
//                         f(self);
//                         return;
//                     }
//                 }
//                 h2.send_status_code(http_status);
//             }
//         }
//     }
//
//     #[inline(always)]
//     fn send_data_partial(&mut self, data: ResponseData) {
//         // self.send_status_code(HttpStatusCode::PARTIAL_CONTENT);
//         match self {
//             HttpSender::H1(h1) => h1.send_data_partial(data),
//             #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
//             HttpSender::H2(h2) => h2.send_data_partial(data),
//         }
//     }
//
//     #[inline(always)]
//     async fn send_data_as_final_response(&mut self, data: ResponseData<'_>) -> Result<(),()> {
//         self.send_status_code(HttpStatusCode::OK);
//         match self {
//             HttpSender::H1(h1) => h1.send_data_as_final_response(data).await,
//             #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
//             HttpSender::H2(h2) => h2.send_data_as_final_response(data).await,
//         }
//     }
//
//     #[inline(always)]
//     fn set_header<K: Display, V: Display>(&mut self, key: K, value: V) {
//         match self {
//             HttpSender::H1(h1) => h1.set_header(key,value),
//             #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
//             HttpSender::H2(h2) => h2.set_header(key,value),
//         }
//     }
//
//     #[inline(always)]
//     fn set_header_ef<'h,K: Into<WaterBytes<'h>>, V: Into<WaterBytes<'h>>>(&mut self, key: K, value: V) {
//         match self {
//             HttpSender::H1(h1) => h1.set_header_ef(key,value),
//             #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
//             HttpSender::H2(h2) => h2.set_header_ef(key,value),
//         }
//     }
//
//     #[inline(always)]
//     async fn send_json<JSON: Serialize>(&mut self, value: &JSON) -> serde_json::Result<()> {
//         self.send_status_code(HttpStatusCode::OK);
//         match self {
//             HttpSender::H1(h1) => h1.send_json(value).await,
//             #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
//             HttpSender::H2(h2) => h2.send_json(value).await,
//         }
//     }
//
//     #[inline(always)]
//     async fn send_str(&mut self, data: &'static str) -> Result<(),()> {
//         self.send_status_code(HttpStatusCode::OK);
//         match self {
//             HttpSender::H1(h1) => h1.send_str(data).await,
//             #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
//             HttpSender::H2(h2) => h2.send_str(data).await,
//         }
//     }
//
//     async fn send_file(&mut self, pc: FileRSender<'_>) -> SendingFileResults {
//         match self {
//             HttpSender::H1(h1) => h1.send_file(pc).await,
//             #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
//             HttpSender::H2(h2) => h2.send_file(pc).await,
//         }
//     }
//
//     #[inline(always)]
//     async fn flush(&mut self) -> Result<(), ()> {
//         match self {
//             HttpSender::H1(h1) => h1.flush().await,
//             #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
//             HttpSender::H2(h2) => h2.flush().await,
//         }
//     }
//
//     #[inline(always)]
//     async fn write_custom_bytes(&mut self, bytes: &[u8]) -> Result<(), WaterErrors<'_>> {
//         match self {
//             HttpSender::H1(h1) => h1.write_custom_bytes(bytes).await,
//             #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
//             HttpSender::H2(h2) => h2.write_custom_bytes(bytes).await,
//         }
//     }
//
//     #[inline(always)]
//     fn extend_write_buffer(&mut self, bytes: &[u8]) {
//         match self {
//             HttpSender::H1(h1) => h1.extend_write_buffer(bytes),
//             #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
//             HttpSender::H2(h2) => h2.extend_write_buffer(bytes),
//         }
//     }
// }
//
// /// Http1 Sender for providing [HttpSenderTrait] implementations for http context that using http 1 protocol to serve connections
// #[doc(hidden)]
// pub struct Http1Sender<'a,'context,const HEADERS_COUNT:usize,const QUERY_COUNT:usize> {
//     pub context: &'a mut Http1Context<'context,HEADERS_COUNT,QUERY_COUNT>,
//     is_status_written: bool,
//     pub(crate) context_accessories: &'a mut ContextAccessories<HEADERS_COUNT,QUERY_COUNT>
// }
//
// impl<'a,'context,const HEADERS_COUNT:usize,const QUERY_COUNT:usize>
// Http1Sender<'a,'context,HEADERS_COUNT,QUERY_COUNT> {
//     pub(crate) fn new(
//         context: &'a mut Http1Context<'context,HEADERS_COUNT,QUERY_COUNT>,
//         context_accessories: &'a mut ContextAccessories<HEADERS_COUNT,QUERY_COUNT>
//     ) -> Http1Sender<'a,'context,HEADERS_COUNT,QUERY_COUNT> {
//         Http1Sender {
//             context,
//             is_status_written: false,
//             context_accessories
//         }
//     }
//
//     pub(crate) async fn write_bytes(&mut self, bytes: &[u8]) -> Result<(),()> {
//         #[cfg(feature = "use_io_uring")]
//         {
//             match self.context.stream {
//                 #[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
//                 HttpStream::AsyncSecure(_) => {
//                     todo!()
//                 }
//                 HttpStream::Async(s) => {
//                     let bs = water_buffer::helper::BytesSliceWrapper::new(bytes);
//                     let (r,_) = s.write_all(bs).await;
//                     if r.is_err() {return Err(())}
//                     return Ok(())
//                 }
//             }
//         }
//         #[cfg(not(feature = "use_io_uring"))]
//         {
//             match self.context.stream.write_all(bytes).await {
//                 Ok(_) => Ok(()),
//                 Err(_) => Err(())
//             }
//         }
//     }
// }
//
// impl<'a,'context,const HEADERS_COUNT:usize,const QUERY_COUNT:usize> HttpSenderTrait for
// Http1Sender<'a,'context,HEADERS_COUNT,QUERY_COUNT> {
//
//     #[inline(always)]
//     fn extend_write_buffer(&mut self, bytes: &[u8]) {
//         self.context.response_buffer.extend_from_slice(bytes);
//     }
//
//     #[inline(always)]
//     fn send_status_code(&mut self, http_status: StatusCode) {
//         if self.is_status_written {return}
//         let buf = &mut self.context.response_buffer;
//         buf.extend_from_slice(b"HTTP/1.1 ");
//         let v = http_status.status.get();
//         #[cfg(not(feature = "use_io_uring"))]
//         {
//             v.put_into(*buf);
//         }
//         #[cfg(feature = "use_io_uring")]
//         {
//             v.put_into(buf);
//         }
//         buf.extend_from_slice(b" ");
//         buf.extend_from_slice(http_status.label.as_bytes());
//         buf.extend_from_slice(b"\r\n");
//         write_date_header(buf);
//         self.is_status_written = true;
//     }
//
//     #[inline]
//     fn send_data_partial(&mut self, data: ResponseData) {
//         let bytes = data.as_bytes();
//         self.context.response_buffer.extend_from_slice(b"\r\n");
//         self.context.response_buffer.extend_from_slice(bytes);
//     }
//
//     #[inline]
//     async fn send_data_as_final_response(&mut self, data: ResponseData<'_>) -> Result<(),()> {
//
//
//         #[cfg(feature = "auto_encode_response")]
//         let ref en_configurations = get_server_config().responding_encoding_configurations;
//
//         let data = data.as_bytes();
//         let len = data.len();
//
//         #[cfg(feature = "auto_encode_response")]
//         if en_configurations.is_not_none() && data.len() >= en_configurations.threshold_for_encoding_response {
//             let accept_encoding = self.context
//                 .request.headers().get_as_str("Accept-Encoding");
//             if let Some(accept_encoding) = accept_encoding {
//                 let encoder = en_configurations.encode(
//                     accept_encoding.into(),
//                     data
//                 ).await;
//                 if let Some(encoder) = encoder {
//                     self.set_header_ef("Content-Encoding",encoder.logic);
//                     let data = encoder.data;
//                     self.context.response_buffer.extend_from_slice(format!("Content-Length: {}\r\n\r\n",data.len()).as_bytes());
//                     self.context.response_buffer.extend_from_slice(data.as_ref());
//                     return Ok(())
//                 }
//             }
//         }
//         self.context.response_buffer.extend_from_slice(b"Content-Length: ");
//         #[cfg(feature = "use_io_uring")]
//         {
//             let buf = &mut self.context.response_buffer;
//             len.put_into(buf);
//         }
//         #[cfg(not(feature = "use_io_uring"))]
//         {
//             len.put_into(self.context.response_buffer);
//         }
//         self.context.response_buffer.extend_from_slice(b"\r\n\r\n");
//         if self.context.request.method_kind() != HttpMethod::Head {
//             self.context.response_buffer.extend_from_slice(data);
//
//         }
//         Ok(())
//     }
//
//     #[inline(always)]
//     fn set_header<K:Display, V:Display>(&mut self, key: K, value: V) {
//         if !self.is_status_written { self.send_status_code(StatusCode::OK);}
//         self.context.response_buffer.extend_from_slice(format!("{key}: {value}\r\n").as_bytes());
//     }
//
//     #[inline(always)]
//     fn set_header_ef<'h,K: Into<WaterBytes<'h>>, V: Into<WaterBytes<'h>>>(&mut self, key: K, value: V) {
//         if !self.is_status_written { self.send_status_code(StatusCode::OK);}
//         let key_bytes = key.into();
//         let value_bytes = value.into();
//
//         if let WaterBytes::Usize(u) = key_bytes {
//             #[cfg(not(feature = "use_io_uring"))]
//             u.put_into(self.context.response_buffer);
//             #[cfg(feature = "use_io_uring")]
//             {
//                 u.put_into(&mut self.context.response_buffer);
//             }
//         } else {
//             self.context.response_buffer.extend_from_slice(key_bytes.as_bytes());
//         }
//         self.context.response_buffer.extend_from_slice(b": ");
//         if let WaterBytes::Usize(v) = value_bytes {
//             #[cfg(not(feature = "use_io_uring"))]
//             v.put_into(self.context.response_buffer);
//             #[cfg(feature = "use_io_uring")]
//             v.put_into(&mut self.context.response_buffer);
//         } else {
//             self.context.response_buffer.extend_from_slice(value_bytes.as_bytes());
//         }
//         self.context.response_buffer.extend_from_slice(b"\r\n");
//     }
//
//     #[inline(always)]
//     async fn send_json<JSON: Serialize>(&mut self, value: &JSON) -> serde_json::Result<()> {
//         self.set_header_ef("content-type","application/json");
//         match serde_json::to_vec(value) {
//             Ok(data) => {
//                 if self.send_data_as_final_response(ResponseData::Slice(data.as_ref())).await.is_ok() {
//                     return Ok(())
//                 }
//                 Err(serde_json::Error::custom("fail"))
//             }
//             Err(e) => Err(e)
//         }
//     }
//
//     #[inline(always)]
//     async fn send_str(&mut self, data: &'static str) -> Result<(),()> {
//         self.send_status_code(StatusCode::OK);
//         self.send_data_as_final_response(ResponseData::Str(data)).await
//     }
//
//     #[cfg(not(feature = "use_io_uring"))]
//     async fn send_file(&mut self, mut pc: FileRSender<'_>) -> SendingFileResults {
//         let may_encode = pc.edit_each_chunk.is_none();
//         let opened = {
//             let accept = self.context.request.headers().get_as_str("Accept-Encoding");
//             open_for_sending(pc.path, pc.range, may_encode, accept.as_deref(),
//                              pc.buffer_size_for_reading_from_file_and_writing_to_stream)
//         };
//         let mut opened = match opened {
//             Ok(o) => o,
//             Err(e) => return e,
//         };
//
//         #[cfg(feature = "encode_files")]
//         if opened.encoding.is_none() && pc.range.is_none() && may_encode
//             && should_encode(opened.file_size, pc.file_size_should_encoded, opened.content_type)
//         {
//             if let Some(ae) = self.context.request.headers().get_as_str("Accept-Encoding") {
//                 let Ok(bytes) = tokio::fs::read(pc.path).await else {
//                     return SendingFileResults::ReadingFileBytesError;
//                 };
//                 let mut conf = EncodingConfigurations::default();
//                 conf.set_logic(EncodingLogic::All);
//                 if let Some(encoded) = conf.encode(ae.into(), &bytes).await {
//                     let body: &[u8] = encoded.data.as_ref();
//                     self.send_status_code(HttpStatusCode::OK);
//                     let ct = opened.content_type.unwrap_or("application/octet-stream");
//                     self.set_header_ef("Content-Type", ct.as_bytes());
//                     if let Some(d) = pc.content_disposition.as_ref() {
//                         self.set_header_ef("Content-Disposition", d);
//                     }
//                     self.set_header_ef("Content-Encoding", encoded.logic);
//                     self.set_header_ef("Vary", "Accept-Encoding");
//                     self.set_header_ef("Content-Length", body.len());
//                     self.extend_write_buffer(b"\r\n");
//                     if self.flush().await.is_err() || self.write_bytes(body).await.is_err() {
//                         return SendingFileResults::ErrorWhileSendingBytesToClient;
//                     }
//                     return SendingFileResults::Success;
//                 }
//             }
//         }
//
//         let mut to_send = opened.len;
//
//         // fast path: headers and body leave in a single write
//         if to_send <= INLINE_LIMIT {
//             let Ok(mut body) = read_small(&mut opened.file, to_send) else {
//                 return SendingFileResults::ReadingFileBytesError;
//             };
//             if let Some(ref mut callback) = pc.edit_each_chunk {
//                 callback(&mut body);
//             }
//             write_file_head(self, &opened, pc.content_disposition.as_ref());
//             self.extend_write_buffer(b"\r\n");
//             self.extend_write_buffer(&body);
//             give_back(body);
//             if self.flush().await.is_err() {
//                 return SendingFileResults::ErrorWhileSendingBytesToClient;
//             }
//             return SendingFileResults::Success;
//         }
//
//         // large files: stream with one bounded buffer
//         write_file_head(self, &opened, pc.content_disposition.as_ref());
//         self.extend_write_buffer(b"\r\n");
//         if self.flush().await.is_err() {
//             return SendingFileResults::ErrorWhileSendingBytesToClient;
//         }
//
//         let mut reader = tokio::fs::File::from_std(opened.file).take(to_send as u64);
//         let mut buffer = Vec::with_capacity(WRITING_FILES_BUF_LEN.min(to_send));
//         while to_send > 0 {
//             buffer.clear();
//             let size = match reader.read_buf(&mut buffer).await {
//                 Ok(0) | Err(_) => return SendingFileResults::ReadingFileBytesError,
//                 Ok(n) => n,
//             };
//             if let Some(ref mut callback) = pc.edit_each_chunk {
//                 callback(&mut buffer[..size]);
//             }
//             if self.write_bytes(&buffer[..size]).await.is_err() {
//                 return SendingFileResults::ErrorWhileSendingBytesToClient;
//             }
//             to_send -= size;
//         }
//         SendingFileResults::Success
//     }
//
//
//
//     #[cfg(feature = "use_io_uring")]
//     async fn send_file(&mut self, mut pc: FileRSender<'_>) -> SendingFileResults {
//         let may_encode = pc.edit_each_chunk.is_none();
//         let opened = {
//             let accept = self.context.request.headers().get_as_str("Accept-Encoding");
//             open_for_sending(pc.path, pc.range, may_encode, accept.as_deref(),
//                              pc.buffer_size_for_reading_from_file_and_writing_to_stream)
//         };
//         let mut opened = match opened {
//             Ok(o) => o,
//             Err(e) => return e,
//         };
//
//         #[cfg(feature = "encode_files")]
//         if opened.encoding.is_none() && pc.range.is_none() && may_encode
//             && should_encode(opened.file_size, pc.file_size_should_encoded, opened.content_type)
//         {
//             if let Some(ae) = self.context.request.headers().get_as_str("Accept-Encoding") {
//                 // blocking read, limited to 2 MB by should_encode
//                 let Ok(bytes) = std::fs::read(pc.path) else {
//                     return SendingFileResults::ReadingFileBytesError;
//                 };
//                 let mut conf = EncodingConfigurations::default();
//                 conf.set_logic(EncodingLogic::All);
//                 if let Some(encoded) = conf.encode(ae.into(), &bytes).await {
//                     let body: &[u8] = encoded.data.as_ref();
//                     self.send_status_code(HttpStatusCode::OK);
//                     let ct = opened.content_type.unwrap_or("application/octet-stream");
//                     self.set_header_ef("Content-Type", ct.as_bytes());
//                     if let Some(d) = pc.content_disposition.as_ref() {
//                         self.set_header_ef("Content-Disposition", d);
//                     }
//                     self.set_header_ef("Content-Encoding", encoded.logic);
//                     self.set_header_ef("Vary", "Accept-Encoding");
//                     self.set_header_ef("Content-Length", body.len());
//                     self.extend_write_buffer(b"\r\n");
//                     if self.flush().await.is_err() || self.write_bytes(body).await.is_err() {
//                         return SendingFileResults::ErrorWhileSendingBytesToClient;
//                     }
//                     return SendingFileResults::Success;
//                 }
//             }
//         }
//
//         let mut to_send = opened.len;
//
//         if to_send <= INLINE_LIMIT {
//             let Ok(mut body) = read_small(&mut opened.file, to_send) else {
//                 return SendingFileResults::ReadingFileBytesError;
//             };
//             if let Some(ref mut callback) = pc.edit_each_chunk {
//                 callback(&mut body);
//             }
//             write_file_head(self, &opened, pc.content_disposition.as_ref());
//             self.extend_write_buffer(b"\r\n");
//             self.extend_write_buffer(&body);
//             give_back(body);
//             if self.flush().await.is_err() {
//                 return SendingFileResults::ErrorWhileSendingBytesToClient;
//             }
//             return SendingFileResults::Success;
//         }
//
//         write_file_head(self, &opened, pc.content_disposition.as_ref());
//         self.extend_write_buffer(b"\r\n");
//         if self.flush().await.is_err() {
//             return SendingFileResults::ErrorWhileSendingBytesToClient;
//         }
//
//         let mut offset = opened.start as u64;
//         let file = tokio_uring::fs::File::from_std(opened.file);
//         let mut buffer = vec![0u8; WRITING_FILES_BUF_LEN.min(to_send)];
//         while to_send > 0 {
//             let (res, returned) = file.read_at(buffer, offset).await;
//             buffer = returned;
//             // tokio-uring reads up to the buffer's capacity, so cap to the range
//             let size = match res {
//                 Ok(0) | Err(_) => return SendingFileResults::ReadingFileBytesError,
//                 Ok(n) => n.min(to_send),
//             };
//             if let Some(ref mut callback) = pc.edit_each_chunk {
//                 callback(&mut buffer[..size]);
//             }
//             if self.write_bytes(&buffer[..size]).await.is_err() {
//                 return SendingFileResults::ErrorWhileSendingBytesToClient;
//             }
//             offset += size as u64;
//             to_send -= size;
//         }
//         SendingFileResults::Success
//     }
//
//     // your io_uring flush is commented out, and the trait requires it
//     #[inline(always)]
//     #[cfg(feature = "use_io_uring")]
//     async fn flush(&mut self) -> Result<(), ()> {
//         if handle_responding(unsafe { self.context.response_buffer.unsafe_clone() }, self.context.stream).await.is_err() {
//             return Err(());
//         }
//         Ok(())
//     }
//
//     #[inline(always)]
//     #[cfg(not(feature = "use_io_uring"))]
//     async fn flush(&mut self) -> Result<(),()> {
//         if handle_responding(self.context.response_buffer,self.context.stream).await.is_err() {
//             return Err(())
//         }
//         Ok(())
//     }
//
//     #[inline(always)]
//     #[cfg(feature = "use_io_uring")]
//     async fn write_custom_bytes(&mut self, bytes: &[u8]) -> Result<(), WaterErrors<'_>> {
//         self.context.response_buffer.extend_from_slice(bytes);
//         if handle_responding(unsafe{self.context.response_buffer.unsafe_clone()},self.context.stream).await.is_err() {
//             return Err(WaterErrors::Server(ServerError::WRITING_TO_STREAM_ERROR))
//         }
//         Ok(())
//     }
//
//     #[cfg(not(feature = "use_io_uring"))]
//     #[inline(always)]
//     async fn write_custom_bytes(&mut self, bytes: &[u8]) -> Result<(), WaterErrors<'_>> {
//         self.context.response_buffer.extend_from_slice(bytes);
//         if handle_responding(self.context.response_buffer,self.context.stream).await.is_err() {
//             return Err(WaterErrors::Server(ServerError::WRITING_TO_STREAM_ERROR))
//         }
//         Ok(())
//     }
// }
//
// /// defining sending file behavior
// #[derive(Debug)]
// pub enum SendingFileResults {
//     /// if file path is not real file
//     FileNotFound,
//     /// error while reading file data
//     ReadingFileBytesError,
//     /// error while opening an existing file
//     ErrorWhileOpeningTheFile,
//     /// error while sending file data bytes to the client
//     ErrorWhileSendingBytesToClient,
//     /// when incoming request is not correct
//     RangesNotSatisfied,
//     /// when sending file successfully to the client
//     Success
// }
//
// impl SendingFileResults {
//     /// when sending file completed successfully
//     pub fn is_success(&self) -> bool {
//         matches!(self, SendingFileResults::Success)
//     }
// }
//
// /// for constructing efficient bytes injector
// pub enum WaterBytes<'a> {
//     Str(&'static str),
//     StringSlice(&'a str),
//     Slice(&'a [u8]),
//     String(String),
//     Usize(usize),
//     Vec(Vec<u8>),
//     None
// }
//
// impl<'a> WaterBytes<'a> {
//     /// convert any type of supported data to &[u8]
//     pub fn as_bytes(&self) -> &'_ [u8] {
//         match self {
//             WaterBytes::Str(s) => s.as_bytes(),
//             WaterBytes::Slice(s) => s,
//             WaterBytes::String(s) => s.as_bytes(),
//             WaterBytes::StringSlice(a) => a.as_bytes(),
//             WaterBytes::Vec(r) => r.as_slice(),
//             _ => panic!("can not convert to bytes")
//         }
//     }
//
//     /// for pushing to buffer
//     #[inline(always)]
//     pub fn push_to(&self, buf: &mut WaterBuffer<u8>) {
//         if let WaterBytes::Usize(u) = self {
//             u.put_into(buf);
//             return
//         }
//         buf.extend_from_slice(self.as_bytes());
//     }
// }
//
// impl<'a> Into<WaterBytes<'a>> for &'a [u8] {
//     fn into(self) -> WaterBytes<'a> {
//         WaterBytes::Slice(self)
//     }
// }
//
// impl<'a> Into<WaterBytes<'a>> for () {
//     fn into(self) -> WaterBytes<'a> {
//         WaterBytes::None
//     }
// }
//
// impl<'a> Into<WaterBytes<'a>> for usize {
//     fn into(self) -> WaterBytes<'a> {
//         WaterBytes::Usize(self)
//     }
// }
//
// impl Into<WaterBytes<'_>> for Vec<u8> {
//     fn into(self) -> WaterBytes<'static> {
//         WaterBytes::Vec(self)
//     }
// }
//
// impl<'a> Into<WaterBytes<'a>> for &'a String {
//     fn into(self) -> WaterBytes<'a> {
//         WaterBytes::StringSlice(self)
//     }
// }
//
// impl<'a> Into<WaterBytes<'a>> for String {
//     fn into(self) -> WaterBytes<'a> {
//         WaterBytes::String(self)
//     }
// }
//
// impl Into<WaterBytes<'_>> for &'static str {
//     fn into(self) -> WaterBytes<'static> {
//         WaterBytes::Str(self)
//     }
// }