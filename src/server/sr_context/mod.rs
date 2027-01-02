mod context_accessories;

use std::borrow::Cow;
use std::cell::UnsafeCell;
use std::collections::HashMap;
#[cfg(not(feature = "use_io_uring"))]
use std::future::PollFn;
use std::net::SocketAddr;
#[cfg(not(feature = "use_io_uring"))]
use std::pin::Pin;
#[cfg(not(feature = "use_io_uring"))]
use std::task::{Context, Poll};
// use bytes:: BytesMut;
use water_buffer::WaterBuffer as BM;

type BytesMut = BM<u8>;

#[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
use bytes::Bytes;

#[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
use h2::RecvStream;
#[cfg(not(feature = "use_io_uring"))]
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf, AsyncReadExt};

#[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
use h2::server::SendResponse;
#[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
use http::Request;
use serde::{Deserialize, Serialize};
use serde::ser::Error;
#[cfg(feature = "use_io_uring")]
use tokio_uring::net::TcpStream;
#[cfg(not(feature = "use_io_uring"))]
use tokio::net::TcpStream;

#[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
use crate::http::Http2Sender;
#[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
use crate::http::request::Http2Getter;
use crate::http::{FileRSender, SendingFileResults};
#[cfg(feature = "lazy_response")]
use crate::http::LazyResponse;
use crate::http::{Http1Sender, HttpSender, HttpSenderTrait, request::IncomingRequest, ResponseData};
use crate::http::request::{DynamicBodyMap, FieldCallBackResult, FormDataAll, HeapXWWWFormUrlEncoded, Http1Getter, HttpGetter, HttpGetterTrait, IBody, IBodyChunks, MultiPartFormDataField, ParsingBodyMechanism, ParsingBodyResults};
use crate::http::request::ParsingBodyResults::{Chunked, FullBody};
use crate::http::status_code::HttpStatusCode;
use crate::server::{get_server_config, MiddlewareResult};
use crate::server::connection::BodyReadingBuffer;
use crate::server::errors::{ServerError, WaterErrors};
use crate::server::matcher::Matcher;
#[cfg(feature = "use_only_http1")]
use water_http_utils::request::headers::HeaderValue;
use water_http_utils::request::HttpMethod;
use crate::server::encoding::{ContentDecoder};
pub use crate::server::sr_context::context_accessories::{ContextAccessories, HeaderInterceptorApplyFor};
use crate::server::sr_context::context_accessories::{BodyBudget, HeaderInterceptorFunction};
#[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
use crate::util::contains_ignore_ascii_case;

pub(crate) enum Protocol<'a, const HEADERS_COUNT: usize
    , const PATH_QUERY_COUNT: usize> {
    #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
    Http2(Http2Context<'a, >),
    Http1(Http1Context<'a, HEADERS_COUNT, PATH_QUERY_COUNT>),
}

impl<'a, const HEADERS_COUNT: usize
    , const PATH_QUERY_COUNT: usize> Protocol<'a, HEADERS_COUNT, PATH_QUERY_COUNT> {
    #[cfg(feature = "use_io_uring")]
    pub(crate) fn from_http1_context(context: Http1Context<'a, HEADERS_COUNT, PATH_QUERY_COUNT>)
                                     -> Protocol<'a, HEADERS_COUNT, PATH_QUERY_COUNT> {
        Protocol::Http1(context)
    }

    #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
    pub(crate) fn from_http2_context(context: Http2Context<'a, >)
                                     -> Protocol<'a, HEADERS_COUNT, PATH_QUERY_COUNT> {
        Protocol::Http2(context)
    }
}


#[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
pub(crate) struct Http2Context<'a> {
    pub request_batch: (Request<RecvStream>, SendResponse<Bytes>),
    content_length: Option<usize>,
    reading_buffer: &'a mut BodyReadingBuffer,
    // path_query: Option<HashMap<String, String>>,
    #[cfg(feature = "accept_transfer_chunked")]
    to_advance: Option<usize>,
}

#[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
fn parse_query_string_to_map(query: Option<&str>, map: &mut Option<HashMap<String, String>>) {
    let mut query = match query {
        None => { return; }
        Some(q) => { q }
    };
    if query.starts_with("?") {
        if query.len() > 2 {
            query = &query[1..];
        }
    }
    let splitter = query.split("&");
    for q in splitter {
        let s: Vec<&str> = q.split("=").collect();
        if s.len() != 2 { continue; }
        match map {
            None => {
                let mut m = HashMap::new();
                m.insert(s.first().unwrap().to_string(), s.last().unwrap().to_string());
                *map = Some(m);
            }
            Some(m) => {
                m.insert(s.first().unwrap().to_string(), s.last().unwrap().to_string());
            }
        }
    }
}

#[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
impl<'a> Http2Context<'a> {
    pub(crate) fn new(request_batch: (Request<RecvStream>, SendResponse<Bytes>), reading_buffer: &'a mut BodyReadingBuffer) -> Self {
        let mut path_query = None;
        parse_query_string_to_map(request_batch.0.uri().query(), &mut path_query);
        Http2Context {
            request_batch,
            content_length: None,
            reading_buffer,
            // path_query,
            #[cfg(feature = "accept_transfer_chunked")]

            to_advance: None,
        }
    }

    pub(crate) fn get_from_headers(&self, key: &str) -> Option<&[u8]> {
        let ref request = self.request_batch.0;
        if let Some(cl) = request.headers().get(key) {
            return Some(cl.as_bytes());
        }
        None
    }
    pub(crate) fn get_from_headers_as_str(&self, key: &str) -> Option<&str> {
        let ref request = self.request_batch.0;
        if let Some(cl) = request.headers().get(key) {
            if let Ok(cl) = cl.to_str() {
                return Some(cl);
            }
        }
        None
    }
    pub(crate) fn content_length(&mut self) -> Option<&usize> {
        if self.content_length.is_some() { return self.content_length.as_ref(); }
        if let Some(cl) = self.get_from_headers_as_str("Content-Length") {
            if let Ok(cl) = cl.parse::<usize>() {
                self.content_length = Some(cl);
                return self.content_length.as_ref();
            }
        }
        None
    }

    /// getter is for getting data from incoming request like body and request quires
    pub fn getter(&mut self) -> Http2Getter<'_> {
        let content_length = *self.content_length().unwrap_or(&0);


        Http2Getter {
            batch: &mut self.request_batch.0,
            content_length,
            reading_buffer: self.reading_buffer,
            #[cfg(feature = "accept_transfer_chunked")]
            to_advance: &mut self.to_advance,
        }
    }
}


#[cfg(feature = "thread_shared_struct")]
pub struct HttpContext<
    'a,
    #[cfg(feature = "use_tokio_send")]
    H: Send + 'static,
    #[cfg(not(feature = "use_tokio_send"))]
    H: 'static,
    #[cfg(not(feature = "use_tokio_send"))]
    SHARED: Clone + 'static,
    #[cfg(feature = "use_tokio_send")]
    SHARED: Clone + Send + 'static,
    const HEADERS_COUNT: usize,
    const PATH_QUERY_COUNT: usize,
>
{
    /// for holding data trough multiple middlewares and functions or handlers
    pub holder: Option<H>,
    pub(crate) protocol: Protocol<'a, HEADERS_COUNT, PATH_QUERY_COUNT>,
    peer: &'a SocketAddr,
    /// saving generic parameters injected with requested path
    pub path_params_map: UnsafeCell<Option<crate::server::capsule::matcher::PathParams<'a>>>,
    pub body_bytes_holder: Option<Vec<u8>>,
    pub thread_shared_struct: Option<SHARED>,
    #[cfg(feature = "lazy_response")]
    pub lazy_response: Option<LazyResponse>,
    context_accessories: ContextAccessories<HEADERS_COUNT, PATH_QUERY_COUNT>,
}


#[cfg(not(feature = "thread_shared_struct"))]
/// http context is a handler wrapper for http requests and operations
/// that help providing very fast handling framework for all http requests types
pub struct HttpContext<
    'a,
    H: 'static,
    const HEADERS_COUNT: usize
    , const PATH_QUERY_COUNT: usize>
{
    /// for holding data trough multiple middlewares and functions or handlers
    pub holder: Option<H>,
    pub(crate) protocol: Protocol<'a, HEADERS_COUNT, PATH_QUERY_COUNT>,
    peer: &'a SocketAddr,
    /// saving generic parameters injected with requested path
    pub path_params_map: UnsafeCell<Option<crate::server::capsule::matcher::PathParams<'a>>>,
    pub body_bytes_holder: Option<Vec<u8>>,
    #[cfg(feature = "lazy_response")]
    pub lazy_response: Option<LazyResponse>,
    context_accessories: ContextAccessories<HEADERS_COUNT, PATH_QUERY_COUNT>,
}


#[cfg(not(feature = "thread_shared_struct"))]
impl<'a,
    #[cfg(feature = "use_tokio_send")]
    H: Send + 'static,
    #[cfg(not(feature = "use_tokio_send"))]
    H,
    const HEADERS_COUNT: usize
    , const PATH_QUERY_COUNT: usize>
HttpContext<'a, H, HEADERS_COUNT, PATH_QUERY_COUNT> {
    #[inline(always)]
    /// for getting connected socket Address
    /// # return `&SocketAddr`
    pub fn get_peer_socket(&self) -> &SocketAddr {
        self.peer
    }

    #[cfg(feature = "lazy_response")]
    #[inline(always)]
    pub fn set_lazy_response(&mut self, res: LazyResponse) {
        self.lazy_response = Some(res);
    }
    pub(crate) fn new(
        protocol: Protocol<'a, HEADERS_COUNT, PATH_QUERY_COUNT>,
        socket: &'a SocketAddr,
    ) ->
        HttpContext<'a, H, HEADERS_COUNT, PATH_QUERY_COUNT>
    {
        #[cfg(not(feature = "lazy_response"))]
        {
            return HttpContext {
                holder: None,
                protocol,
                peer: socket,
                path_params_map: UnsafeCell::new(None)
                ,
                body_bytes_holder: None,
                context_accessories: ContextAccessories::default(),
            };
        }
        #[cfg(feature = "lazy_response")]
        HttpContext {
            holder: None,
            protocol,
            peer: socket,
            path_params_map: UnsafeCell::new(None),
            body_bytes_holder: None,
            lazy_response: None,
            context_accessories: ContextAccessories::default(),
        }
    }

    #[inline(always)]
    /// returning getter struct for getting info from incoming request very easley and
    /// for making a less ram usage for better performance
    pub fn getter<'f>(&'f mut self) -> HttpGetter<'f, 'a, HEADERS_COUNT, PATH_QUERY_COUNT> {
        match &mut self.protocol {
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            Protocol::Http2(h2) => { HttpGetter::H2(h2.getter()) }
            Protocol::Http1(h1) => { HttpGetter::H1(h1.getter()) }
        }
    }


    #[cfg(all(feature = "use_only_http1", not(feature = "use_io_uring")))]
    pub unsafe fn get_write_buffer(&mut self) -> &mut BytesMut {
        match &mut self.protocol {
            Protocol::Http1(h) => {
                h.response_buffer
            }
        }
    }
    #[cfg(feature = "use_io_uring")]
    #[cfg(feature = "use_only_http1")]
    pub unsafe fn get_write_buffer(&mut self) -> BytesMut {
        match &mut self.protocol {
            Protocol::Http1(h) => {
                h.response_buffer.unsafe_clone()
            }
        }
    }
    #[inline(always)]
    /// getting the full body bytes from stream
    /// this function will make context allocate heap memory for holding bytes together
    /// and not use the same buffer bytes because the buffer would be busy handling another request and
    /// can not be interpreted by the current thread, and also we need to hold the body bytes for you
    /// to the next use
    /// # Note :
    /// this function is generate body bytes in heap and it`s less efficient than using getter() function
    /// but also using getter is much more code you need to write , and also you need to know what are you doing
    /// to make it super efficient
    /// [HttpGetter]
    ///
    /// to use getter you can call
    /// ```shell
    /// context.getter()
    /// ```
    pub async fn get_body_full_bytes(&mut self) -> Result<Option<&Vec<u8>>, WaterErrors<'_>> {
        if self.body_bytes_holder.is_some() {
            return Ok(self.body_bytes_holder.as_ref());
        }

        let max_body = get_server_config().max_request_size;
        #[cfg(feature = "accept_transfer_chunked")]
        {
            if self.is_transfer_chunked() {
                let mut local_budget = BodyBudget::new();
                let mut getter = self.getter();
                let mut full_bytes = Vec::with_capacity(128);
                if let Chunked(IBodyChunks::Chunked(mut chunk_reader))
                    = getter.get_body_by_mechanism(ParsingBodyMechanism::ChunkedTransferEncoding).await {
                    let handling_chunk = chunk_reader.on_chunk_detected(
                        |_chunk, data| {
                            if full_bytes.len().saturating_add(data.len()) > max_body {
                                return Err(());
                            }
                            if !local_budget.try_reserve(data.len()) {
                                return Err(());
                            }
                            full_bytes.extend_from_slice(data);
                            Ok(None)
                        }
                    ).await;
                    if handling_chunk.is_err() { return Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST)); }
                    self.context_accessories.body_budget.absorb(local_budget);
                    self.body_bytes_holder = Some(full_bytes);
                    return Ok(self.body_bytes_holder.as_ref());
                }
            }
        }

        let mut local_budget = BodyBudget::new();
        let mut getter = self.getter();


        let puller = getter.get_body_by_mechanism(
            ParsingBodyMechanism::JustBytes
        ).await;
        match puller {
            Chunked(chunks) => {
                if let IBodyChunks::Bytes(mut puller) = chunks {
                    let mut bytes = vec![];
                    if let Ok(()) = puller.on_chunk(
                        |c| {
                            if bytes.len().saturating_add(c.len()) > max_body {
                                return Err(());
                            }
                            if !local_budget.try_reserve(c.len()) {
                                return Err(());
                            }
                            bytes.extend_from_slice(c);
                            return Ok(());
                        }
                    ).await {
                        self.context_accessories.body_budget.absorb(local_budget);
                        self.body_bytes_holder = Some(bytes);
                        return Ok(self.body_bytes_holder.as_ref());
                    }
                }
            }
            FullBody(body) => {
                if let IBody::Bytes(body_bytes) = body {
                    #[cfg(feature = "debugging")]
                    {
                        tracing::debug!("binary body bytes [] {:?}",String::from_utf8_lossy(body_bytes));
                    }
                    if body_bytes.len() > 4096 && !local_budget.try_reserve(body_bytes.len()) {
                        return Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST));
                    }
                    let owned = body_bytes.to_vec();
                    self.context_accessories.body_budget.absorb(local_budget);
                    self.body_bytes_holder = Some(owned);

                    return Ok(self.body_bytes_holder.as_ref());
                }
                return Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST));
            }
            ParsingBodyResults::None => { return Ok(None); }
            ParsingBodyResults::Err(_) => {
                return
                    Err(
                        WaterErrors::Server(ServerError::HANDLING_INCOMING_BODY_ERROR)
                    );
            }
        }
        return Err(WaterErrors::Server(ServerError::HANDLING_INCOMING_BODY_ERROR));
    }


    pub fn is_transfer_chunked(&self)->bool{
        match &self.protocol {
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            Protocol::Http2(h2) => {
                h2.request_batch
                    .0
                    .headers()
                    .get("Transfer-Encoding")
                    .and_then(|c| c.to_str().ok())
                    .map(|c| contains_ignore_ascii_case(c, "chunked"))
                    .unwrap_or(false)
            }
            Protocol::Http1(h) => {
                h.request.headers().chunked
            }
        }
    }

    /// Returns the full request body, reading any missing part from the connection.
    ///
    /// The body is buffered in memory, so later calls return it without
    /// reading from the network again.
    ///
    /// # Returns
    /// - `Some(Ok(body))`: the body was read successfully.
    /// - `Some(Err(_))`: the body exceeds `MAX_BODY`, the read failed, or the
    ///   HTTP/1 client disconnected before sending all of it.
    /// - `None`: HTTP/1 only, when `content_length()` returns `None`.
    ///   Chunked bodies are not decoded here.
    ///
    /// # Cancel safety
    /// For HTTP/1, partial data stays in `body_reading_buffer`, so a later call
    /// can resume (assuming `read_len` is cancel safe). For HTTP/2, dropping the
    /// future midway loses the chunks already received.
    pub async fn get_body_bytes_ef(&mut self) -> Option<Result<&'_ [u8], WaterErrors<'_>>> {
        let max_body: usize = get_server_config().max_request_size; // 2 MiB
        let bad = || Some(Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST)));

        #[cfg(feature = "accept_transfer_chunked")]
        {
            if self.is_transfer_chunked() {
                let mut local_budget = BodyBudget::new();
                let mut getter = self.getter();
                let mut full_bytes = Vec::with_capacity(128);
                if let Chunked(IBodyChunks::Chunked(mut chunk_reader))
                    = getter.get_body_by_mechanism(ParsingBodyMechanism::ChunkedTransferEncoding).await {
                    let handling_chunk = chunk_reader.on_chunk_detected(
                        |_chunk, data| {
                            if full_bytes.len().saturating_add(data.len()) > max_body {
                                return Err(());
                            }
                            if !local_budget.try_reserve(data.len()) {
                                return Err(());
                            }
                            full_bytes.extend_from_slice(data);
                            Ok(None)
                        }
                    ).await;
                    if handling_chunk.is_err() { return bad(); }
                    self.context_accessories.body_budget.absorb(local_budget);
                    self.body_bytes_holder = Some(full_bytes);
                    return Some(Ok(self.body_bytes_holder.as_ref().unwrap()));
                }
            }
        }
        match &mut self.protocol {
            Protocol::Http1(context) => {
                let content_length = context.content_length()?.clone();
                if content_length > max_body {
                    return bad();
                }
                // Bytes already received along with the request headers.
                let left_bytes: &'a [u8] = context.left_bytes;
                // Must be cleared between requests on the same connection.
                let bf = &mut context.body_reading_buffer;

                if bf.is_empty() {
                    // Fast path: the whole body is already here, so no copy is needed.
                    if left_bytes.len() >= content_length {
                        return Some(Ok(&left_bytes[..content_length]));
                    }
                    if content_length > 4096 && !self.context_accessories.body_budget.try_reserve(content_length) {
                        return bad();
                    }
                    // Keep the part we have, with room for the rest.
                    bf.reserve(content_length);
                    bf.extend_from_slice(left_bytes);
                }

                // One read may return only part of the body, so loop until complete.
                while bf.len() < content_length {
                    // Never read past this body, so the next pipelined request stays in the socket.
                    let rem = content_length - bf.len();
                    match bf.read_len(context.stream, rem as u64).await {
                        // Ok(0) means the client closed the connection early.
                        Ok(0) | Err(_) => return bad(),
                        Ok(_) => {}
                    }
                }
                Some(Ok(&context.body_reading_buffer[..content_length]))
            }
            #[cfg(not(feature = "use_only_http1"))]
            Protocol::Http2(context) => {
                // Read the stream only once; later calls use the cached bytes.
                if self.body_bytes_holder.is_none() {
                    let body = context.request_batch.0.body_mut();
                    let mut data = Vec::new();

                    // Collect DATA frames until the client finishes the stream.
                    while let Some(chunk) = body.data().await {
                        let Ok(chunk) = chunk else { return bad(); };
                        // Check the size before appending.
                        if data.len() + chunk.len() > max_body {
                            return bad();
                        }
                        if !self.context_accessories.body_budget.try_reserve(chunk.len()) {
                            return bad();
                        }
                        data.extend_from_slice(&chunk);
                        // Give the capacity back so the client can keep sending.
                        if body.flow_control().release_capacity(chunk.len()).is_err() {
                            return bad();
                        }
                    }
                    self.body_bytes_holder = Some(data);
                }
                self.body_bytes_holder.as_deref().map(Ok)
            }
        }
    }

    /// Returns the full request body, decompressed when the client compressed it.
    ///
    /// - Reads the `Content-Encoding` header and loads the whole body into memory
    ///   (see [`Self::get_body_full_bytes`]).
    /// - If the header names a supported algorithm
    ///   (`zstd`, `br`, `gzip`, `deflate`, `lz4`, `bzip2`, `snappy`),
    ///   the body is decoded and returned as [`Cow::Owned`].
    /// - If there is no `Content-Encoding` header, or it names an algorithm we don't know,
    ///   the original body is returned as [`Cow::Borrowed`] (no copy).
    ///
    /// # Returns
    /// - `Ok(None)` when the request has no body.
    /// - `Ok(Some(Cow))` with the decoded body, or the original body when it was not encoded.
    /// - `Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST))` when the header says the body
    ///   is encoded but decoding fails (corrupt data, wrong algorithm, or the decoded output
    ///   exceeds the decoder's size limit).
    /// - Any error from [`Self::get_body_full_bytes`], for example when reading the body fails.
    ///
    /// # Notes
    /// - The stored body is never modified, so it is safe to call this more than once.
    ///   Each call on an encoded body decodes it again.
    /// - Decoding is capped by the [`ContentDecoder`] max size, which protects against
    ///   decompression bombs.
    pub async fn get_body_full_bytes_encoded_or_original(&mut self) -> Result<Option<Cow<'_, [u8]>>, WaterErrors<'_>> {
        // owned logic, so nothing keeps `self` borrowed
        let logic = self.get_from_headers("Content-Encoding")
            .and_then(|c| ContentDecoder::detect(c.as_ref()));

        // Acquire the decode slot and reject oversized compressed bodies BEFORE buffering.
        let _decode_guard = if logic.is_some() {
            if self.content_length().is_some_and(|&cl| cl > crate::server::encoding::DEFAULT_MAX_DECODED_SIZE) {
                return Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST));
            }
            Some(crate::server::encoding::DecodeGuard::acquire()
                .ok_or(WaterErrors::Http(HttpStatusCode::BAD_REQUEST))?)
        } else {
            None
        };

        let data = match self.get_body_full_bytes().await? {
            None => return Ok(None),
            Some(d) => d,
        };

        match logic {
            // not encoded (or unknown algorithm): hand back the original bytes
            None => Ok(Some(Cow::Borrowed(data.as_slice()))),
            Some(logic) => match ContentDecoder::new(data, logic).decode_guarded() {
                Some(decoded) => Ok(Some(Cow::Owned(decoded))),
                None => Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST)),
            },
        }
    }


    /// Iterates over all request headers for the active HTTP protocol and invokes
    /// `fun` with each header's name (as `&str`) and raw value (as `&[u8]`).
    ///
    /// Note: Although the function is `async`, it currently performs no `.await`
    /// points, and `fun` is invoked synchronously for each header.
    pub fn headers_for_each(&self, mut fun: impl FnMut(&str, &[u8])) {
        match &self.protocol {
            // HTTP/1.x: read parsed header lines and pass each key/value pair to `fun`.
            Protocol::Http1(h) => {
                let h = h.request.headers();
                let lines = h.lines();
                lines.iter().for_each(|l| {
                    let key = l.key;
                    let value = l.value.as_bytes();
                    fun(key, value)
                });
            }
            // HTTP/2: only compiled when HTTP/2 support is enabled by feature flags.
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            Protocol::Http2(c) => {
                let h = c.request_batch.0.headers();
                h.iter().for_each(|(k, v)| {
                    // Normalize header name to &str and pass raw bytes for the value.
                    let name = k.as_str();
                    let value = v.as_bytes();
                    fun(name, value)
                });
            }
        }
    }



    // Then call it at the very top of `serve_ef_inner`, before routing:
    //
    //     if self.solve_conflicts().await.is_err() {
    //         return ServingRequestResults::Stop;
    //     }
    /// for getting the body parsed as [Deserialize] json struct
    pub async fn get_body_as_json<'b, V: Deserialize<'b>>(&mut self) -> Result<V, serde_json::Error> {
        let body = self.get_body_full_bytes().await;
        match body {
            Ok(Some(data)) => {
                let res = serde_json::from_slice(
                    unsafe {
                        (data.as_ref() as *const [u8]).as_ref().unwrap()
                    }
                );
                res
            }
            _ => { Err(serde_json::Error::custom("can not retrieve incoming body bytes")) }
        }
    }

    #[inline(always)]
    /// getting body as multipart form data [FormDataAll]
    pub async fn get_body_as_multipart(&mut self) -> Result<FormDataAll, WaterErrors<'_>> {
        let mut body = self.getter();
        let body = body.get_body_by_mechanism(
            ParsingBodyMechanism::FormData
        ).await;
        match body {
            Chunked(a) => {
                if let IBodyChunks::FormData(data) = a {
                    if let Ok(data) = data.to_form_data_all().await {
                        return Ok(data);
                    }
                }
            }
            FullBody(f) => {
                if let IBody::MultiPartFormData(data) = f {
                    return Ok(data);
                }
            }
            _ => {}
        };

        Err(
            WaterErrors::Http(HttpStatusCode::BAD_REQUEST)
        )
    }


    /// getting body as multipart but in efficient way with zero allocation
    /// getting body as multipart but in efficient way with zero allocation
    pub async fn get_body_as_multipart_ef(
        &mut self,
        callback: impl for<'f> FnMut(&'f MultiPartFormDataField<'f>, &'f [u8], bool) -> FieldCallBackResult<'f>,
    ) -> Result<(), ()> {
        let mut getter = self.getter();
        let body = getter.get_body_by_mechanism(
            ParsingBodyMechanism::FormData
        ).await;

        match body {
            Chunked(IBodyChunks::FormData(mut data)) => {
                return data.on_field_detected(callback).await.map_err(|_| ());
            }
            _ => {}
        }
        Err(())
    }


    #[cfg(not(feature = "enable_dynamic_body_cache"))]
    #[inline(always)]
    /// returning dynamic trait that would be for getting values from body using
    /// keys
    pub async fn get_body_map(&mut self) -> Result<DynamicBodyMap, WaterErrors<'_>> {
        let mut getter = self.getter();
        match getter.get_body().await {
            Chunked(bo) => {
                match bo {
                    IBodyChunks::FormData(mut multipart_form) => {
                        let mut fu = FormDataAll::new();
                        if multipart_form.on_field_detected(
                            |field, data, _is_last| {
                                fu.push(field, data);
                                Ok(None)
                            }
                        ).await.is_ok() {
                            return Ok(DynamicBodyMap::FormField(fu));
                        }
                    }

                    _ => {}
                }
            }

            FullBody(full_body) => {
                match full_body {
                    IBody::MultiPartFormData(data) => {
                        return Ok(DynamicBodyMap::FormField(data));
                    }
                    IBody::XWWWFormUrlEncoded(data) => {
                        return Ok(DynamicBodyMap::Xww(
                            HeapXWWWFormUrlEncoded::new(
                                &data
                            )
                        ));
                    }
                    _ => {}
                }
            }
            _ => {}
        };
        Err::<DynamicBodyMap, WaterErrors<'_>>(
            WaterErrors::Http(
                HttpStatusCode::BAD_REQUEST
            )
        )
    }


    #[cfg(feature = "enable_dynamic_body_cache")]
    #[inline(always)]
    /// returning dynamic trait that would be for getting values from body using
    /// keys
    pub async fn get_body_map<'v>(
        &'v mut self,
    ) -> Result<&'v DynamicBodyMap, WaterErrors<'v>> {
        if self.context_accessories.cached_body.is_none() {
            let mut getter = self.getter();

            let body = match getter.get_body().await {
                Chunked(bo) => match bo {
                    IBodyChunks::FormData(mut multipart_form) => {
                        let mut fu = FormDataAll::new();
                        if multipart_form
                            .on_field_detected(|field, data, _is_last| {
                                fu.push(field, data);
                                Ok(None)
                            })
                            .await
                            .is_ok()
                        {
                            DynamicBodyMap::FormField(fu)
                        } else {
                            return Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST));
                        }
                    }

                    _ => {
                        return Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST));
                    }
                },

                FullBody(full_body) => match full_body {
                    IBody::MultiPartFormData(data) => {
                        DynamicBodyMap::FormField(data)
                    }

                    IBody::XWWWFormUrlEncoded(data) => {
                        DynamicBodyMap::Xww(
                            HeapXWWWFormUrlEncoded::new(&data)
                        )
                    }

                    _ => {
                        return Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST));
                    }
                },

                _ => {
                    return Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST));
                }
            };

            self.context_accessories.cached_body = Some(body);
        }

        Ok(self.context_accessories.cached_body.as_ref().unwrap())
    }
    #[inline(always)]
    /// this function return the original data on the request buffer on memory ,and
    /// it is very fast and memory safe function ,and it has zero allocation for data
    pub fn get_from_headers_as_bytes(&self, key: &str) -> Option<&[u8]> {
        match &self.protocol {
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            Protocol::Http2(h2) => {
                return h2.get_from_headers(key);
            }
            Protocol::Http1(h1) => {
                h1.request.headers().get_as_bytes(key)
            }
        }
    }


    #[cfg(feature = "use_only_http1")]
    #[inline]
    pub fn get_from_headers_as_header_value(&self, key: &str) -> Option<&HeaderValue<'a>> {
        match &self.protocol {
            Protocol::Http1(h1) => {
                h1.request.headers().get(key)
            }
            // _=>{None}
        }
    }

    #[inline(always)]
    /// this function just convert the bytes that come from [self.get_from_headers]
    /// to `Cow<'_,str>`
    ///  return [`Cow<'_,str>`]
    ///
    /// please note that rust could allocate new memory for holding [Cow] when it`s converted
    /// from clean bytes
    pub fn get_from_headers(&self, key: &str) -> Option<Cow<'_, str>> {
        if let Some(data) = self.get_from_headers_as_bytes(key) {
            return Some(String::from_utf8_lossy(data));
        }
        None
    }

    #[inline(always)]
    /// getting content body length if request has body it will return [usize] as content length
    /// else it's returning [None]
    pub fn content_length(&mut self) -> Option<&usize> {
        match &mut self.protocol {
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            Protocol::Http2(h2) => {
                h2.content_length()
            }
            Protocol::Http1(h1) => {
                h1.content_length()
            }
        }
    }

    // pub (crate) fn total_h1_request_headers_size(&self)->usize{
    //     match &self.protocol {
    //         Protocol::Http2(_) => {panic!("not supported in http2")}
    //         Protocol::Http1(h1) => {h1.request.get_total_headers_length()}
    //     }
    // }
    /// getting sender for sending all types of data to client
    #[inline(always)]
    pub fn sender(&mut self) -> HttpSender<'_, 'a, HEADERS_COUNT, PATH_QUERY_COUNT> {
        match &mut self.protocol {
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            Protocol::Http2(h2) => {
                HttpSender::H2(Http2Sender::new(h2, &mut self.context_accessories))
            }
            Protocol::Http1(h1) => {
                HttpSender::H1(Http1Sender::new(h1, &mut self.context_accessories))
            }
        }
    }

    #[inline]
    pub fn set_headers_interceptor(&mut self, status: HeaderInterceptorApplyFor, interceptor: HeaderInterceptorFunction<HEADERS_COUNT, PATH_QUERY_COUNT>) {
        self.context_accessories.initial_interceptor = Some((status, interceptor));
    }

    #[inline(always)]
    /// for setting Date header in http response with the current timestamp efficiently
    pub fn set_date_header(&mut self) {
        #[cfg(not(feature = "never_send_date_header"))]
        {
            let mut sender = self.sender();
            sender.send_status_code(HttpStatusCode::OK);
            let date = httpdate::fmt_http_date(std::time::SystemTime::now());
            sender.set_header_ef("Date", date);
        }
    }
    #[inline(always)]
    /// for sending [`&str`] values to the client
    pub async fn send_str(&mut self, value: &'static str) -> Result<(), ()> {
        let mut sender = self.sender();
        sender.send_status_code(HttpStatusCode::OK);
        sender.send_str(value).await
    }


    #[inline(always)]
    /// for sending back status code as final response
    pub async fn send_status_code_as_final_response(&mut self, status: HttpStatusCode) {
        let mut sender = self.sender();
        sender.send_status_code(status);
        _ = sender.send_data_as_final_response(ResponseData::Str("")).await;
    }

    #[inline(always)]
    /// for sending html text
    /// this function is basically set the content type of http response to text/html
    /// to let the browsers or the client knows what is coming
    pub async fn send_html_text(&mut self, value: &str) -> Result<(), ()> {
        let mut sender = self.sender();
        sender.send_status_code(HttpStatusCode::OK);
        sender.set_header_ef("Content-Type", "Text/html");
        sender.send_data_as_final_response(ResponseData::Slice(value.as_bytes())).await
    }
    #[inline(always)]
    /// for sending json data
    pub async fn send_json(&mut self, json: &impl Serialize) -> serde_json::Result<()> {
        let mut sender = self.sender();
        sender.send_status_code(HttpStatusCode::OK);
        return sender.send_json(json).await;
    }


    #[inline(always)]
    /// for sending normal str data without static lifetime
    pub async fn send_string_slice(&mut self, value: &str) -> Result<(), ()> {
        let mut sender = self.sender();
        sender.send_status_code(HttpStatusCode::OK);
        sender.send_data_as_final_response(
            ResponseData::Slice(value.as_bytes())
        ).await
    }


    #[inline(always)]
    pub async fn redirect_back(&mut self) -> Result<(), ()> {
        let path = self.path().to_string();
        return self.redirect(&path).await;
    }

    #[inline(always)]
    /// for returning redirect response to the client
    pub async fn redirect(&mut self, url: &str) -> Result<(), ()> {
        let mut sender = self.sender();
        sender.send_status_code(HttpStatusCode::SEE_OTHER);
        sender.set_header_ef("Location", url.as_bytes());
        sender.send_data_as_final_response(ResponseData::Slice(&[])).await
    }
    #[inline(always)]
    /// for returning redirect response to the client with specific status code
    pub async fn redirect_with_status(&mut self, url: &str, status: HttpStatusCode) -> Result<(), ()> {
        let mut sender = self.sender();
        sender.send_status_code(status);
        sender.set_header_ef("Location", url.as_bytes());
        sender.send_data_as_final_response(ResponseData::Slice(&[])).await
    }


    // getter is for getting data from incoming request like body and request quires
    // pub fn  getter<'b>(&'b mut self) ->HttpGetter<'b,'a,Stream, HEADERS_COUNT, PATH_QUERY_COUNT> {
    //     HttpGetter::new(&mut self.protocol)
    // }


    /// None: no usable range, send the whole file
    /// Some(Err): answer 416
    /// Some(Ok((start, end))): end is exclusive
    #[inline(always)]
    /// for sending files this function auto support for sending videos
    pub async fn send_file(&mut self, file: FileRSender<'_>) -> SendingFileResults {
        let mut sender = self.sender();
        let res = sender.send_file(file).await;
        if matches!(res, SendingFileResults::RangesNotSatisfied) {
            _ = self
                .send_status_code_as_final_response(HttpStatusCode::RANGE_NOT_SATISFIABLE)
                .await;
        }
        res
    }

    #[inline(always)]
    /// getting the path from incoming request
    pub fn path(&self) -> &str {
        match &self.protocol {
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]

            Protocol::Http2(h2) => {
                let ref request = h2.request_batch.0;
                request.uri().path()
            }
            Protocol::Http1(h1) => {
                h1.request.path()
            }
        }
    }

    #[inline(always)]
    /// getting incoming request method
    pub fn method(&self) -> &str {
        match &self.protocol {
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            Protocol::Http2(h2) => {
                let ref request = h2.request_batch.0;
                request.method().as_str()
            }
            Protocol::Http1(h1) => {
                h1.request.method()
            }
        }
    }

    #[inline(always)]
    /// getting from path generic injected parameters
    /// like <http://example.com/test/{id}>
    /// here id is a generic parameter
    pub fn get_from_path_params(&self, key: &str) -> Option<&'a str> {
        let v = unsafe { &*self.path_params_map.get() };
        if let Some(p) = v {
            return p.get(key);
        }
        None
    }

    /// getting data from path query
    ///
    /// like <http://example.com/test?id=1>
    /// here you can get id value using this method
    #[inline(always)]
    pub fn get_from_path_query(&self, key: &str) -> Option<Cow<'_, str>> {
        match &self.protocol {
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            Protocol::Http2(h2) => h2
                .request_batch
                .0
                .uri()
                .query()?
                .rsplit('&')
                .filter_map(|pair| pair.split_once('='))
                .find(|(k, _)| *k == key)
                .map(|(_, v)| Cow::Borrowed(v)),

            Protocol::Http1(h1) => h1.request.get_from_path_query(key).map(Cow::Borrowed),
        }
    }


    /// All query pairs in request order, borrowed from the request.
    /// Repeated keys are kept, and a key without `=` gets an empty value.
    /// Values are not percent-decoded.
    #[inline]
    pub fn path_query_pairs(&self) -> impl Iterator<Item = (&str, &str)> {
        let query: &str = match &self.protocol {
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            Protocol::Http2(h2) => h2.request_batch.0.uri().query().unwrap_or(""),

            Protocol::Http1(h1) => h1
                .request
                .path()
                .split_once('?')
                .map_or("", |(_, q)| q),
        };

        query
            .split('&')
            .filter(|pair| !pair.is_empty())
            .map(|pair| pair.split_once('=').unwrap_or((pair, "")))
    }

    #[inline(always)]
    pub(crate) async fn serve_ef(
        &mut self,
        matcher: Matcher<H, HEADERS_COUNT, PATH_QUERY_COUNT>,
    ) -> ServingRequestResults {
        #[cfg(feature = "apply_serving_request_timeout")]
        {
            let timeout_secs = crate::server::get_server_config().max_request_timeout_in_seconds;
            let duration = std::time::Duration::from_secs(timeout_secs);
            match tokio::time::timeout(duration, self.serve_ef_inner(matcher)).await {
                Ok(result) => return result,
                Err(_) => {
                    #[cfg(feature = "debugging")]
                    {
                        println!("serve_ef: request timed out after {}s", timeout_secs);
                    }
                    return ServingRequestResults::Done;
                }
            }
        }

        #[cfg(not(feature = "apply_serving_request_timeout"))]
        self.serve_ef_inner(matcher).await
    }


    #[inline(always)]
    pub fn method_kind(&self) -> HttpMethod {
        match &self.protocol {
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            Protocol::Http2(h2) => {
                HttpMethod::from_bytes(h2.request_batch.0.method().as_str().as_bytes())
            }
            // already worked out by the parser
            Protocol::Http1(h1) => h1.request.method_kind(),
        }
    }

    #[inline(always)]
    async fn serve_ef_inner(
        &mut self,
        matcher: Matcher<H, HEADERS_COUNT, PATH_QUERY_COUNT>,
    ) -> ServingRequestResults {
        if matches!(
       self.method_kind(),
       HttpMethod::Other | HttpMethod::Connect | HttpMethod::Trace
        ) {
            self.send_status_code_as_final_response(HttpStatusCode::NOT_IMPLEMENTED).await;
            return ServingRequestResults::Done;
        }

        let incoming_method = self.method();
        // `self.protocol` is immutable for the lifetime of `HttpContext<'a, ...>`,
        // so borrowing `path` as `'a` avoids allocating `String`s for dynamic route params.
        let path: &'a str = unsafe { &*(self.path() as *const str) };
        let r = matcher.match_path(incoming_method, path);


        if let Some((holder, param)) = r {
            if let Some(p) = param {
                let path_params_cell = unsafe { &mut *self.path_params_map.get() };
                *path_params_cell = Some(p);
            }

            // Extract raw pointers to the data while we still have the borrow
            let middlewares_ptr = holder.father_middlewares.as_ptr();
            let middlewares_len = holder.father_middlewares.len();
            let handler = holder.func;
            #[cfg(feature = "lazy_response")]
                let interceptors_ptr = holder.father_interceptors.as_ptr();
            #[cfg(feature = "lazy_response")]
                let interceptors_len = holder.father_interceptors.len();
            #[cfg(feature = "lazy_response")]
                let apply_interceptors = holder.controller.apply_parents_interceptors;
            // Drop the borrow by ending the scope
            let _ = r;

            // Now reconstruct the slice from raw pointer
            // SAFETY: The middleware slice is part of the controller which is 'static,
            // so it's guaranteed to outlive this function call
            if holder.controller.apply_parents_middlewares {
                let middlewares = unsafe {
                    std::slice::from_raw_parts(middlewares_ptr, middlewares_len)
                };

                // middleware chain
                for m in middlewares {
                    match m(self).await {
                        MiddlewareResult::Pass => continue,
                        MiddlewareResult::Stop => return ServingRequestResults::Done,
                    }
                }
            }
            // handler
            handler(self).await;
            #[cfg(feature = "lazy_response")]
            {
                if apply_interceptors {
                    let interceptors = unsafe {
                        std::slice::from_raw_parts(interceptors_ptr, interceptors_len)
                    };

                    for interceptor in interceptors {
                        interceptor(self).await;
                    }
                }

                if let Some(response) = self.lazy_response.take() {
                    let mut sender = self.sender();
                    sender.send_status_code(response.http_status_code.clone());
                    _ = (&response.headers).iter().for_each(|(k, v)| {
                        sender.set_header(k, v);
                    });
                    if sender.send_data_as_final_response(
                        ResponseData::Slice(&response.response_data)
                    ).await.is_err() {
                        return ServingRequestResults::Stop;
                    }
                }
            }
            return ServingRequestResults::Done;
        }

        #[cfg(feature = "debugging")]
        {
            println!("Not Found incoming path {:?}", path);
        }
        self.send_status_code_as_final_response(HttpStatusCode::NOT_FOUND).await;

        ServingRequestResults::Done
    }
}


#[cfg(feature = "thread_shared_struct")]
impl<'a,
    #[cfg(feature = "use_tokio_send")]
    H: Send + 'static,
    #[cfg(not(feature = "use_tokio_send"))]
    H,
    #[cfg(not(feature = "use_tokio_send"))]
    SHARED: Clone,
    #[cfg(feature = "use_tokio_send")]
    SHARED: Clone + Send + 'static,
    const HEADERS_COUNT: usize
    , const PATH_QUERY_COUNT: usize>
HttpContext<'a, H, SHARED, HEADERS_COUNT, PATH_QUERY_COUNT> {
    /// for getting connected socket Address
    /// # return `&SocketAddr`
    pub fn get_peer_socket(&self) -> &SocketAddr {
        self.peer
    }

    #[cfg(feature = "lazy_response")]
    pub fn set_lazy_response(&mut self, lazy_response: LazyResponse) {
        self.lazy_response = Some(lazy_response);
    }

    #[cfg(feature = "lazy_response")]
    pub(crate) fn new(
        protocol: Protocol<'a, HEADERS_COUNT, PATH_QUERY_COUNT>,
        socket: &'a SocketAddr,
    ) ->
        HttpContext<'a, H, SHARED, HEADERS_COUNT, PATH_QUERY_COUNT>
    {
        HttpContext {
            holder: None,
            protocol,
            peer: socket,
            path_params_map: UnsafeCell::new(None),
            body_bytes_holder: None,
            thread_shared_struct: None,
            lazy_response: None,
            context_accessories: ContextAccessories::default(),
        }
    }
    #[cfg(not(feature = "lazy_response"))]
    pub(crate) fn new(
        protocol: Protocol<'a, HEADERS_COUNT, PATH_QUERY_COUNT>,
        socket: &'a SocketAddr,
    ) ->
        HttpContext<'a, H, SHARED, HEADERS_COUNT, PATH_QUERY_COUNT>
    {
        HttpContext {
            holder: None,
            protocol,
            peer: socket,
            path_params_map: UnsafeCell::new(None),
            body_bytes_holder: None,
            thread_shared_struct: None,
            context_accessories: ContextAccessories::default(),
        }
    }


    /// returning getter struct for getting info from incoming request very easley and
    /// for making a less ram usage for better performance
    pub fn getter<'f>(&'f mut self) -> HttpGetter<'f, 'a, HEADERS_COUNT, PATH_QUERY_COUNT> {
        match &mut self.protocol {
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            Protocol::Http2(h2) => { HttpGetter::H2(h2.getter()) }
            Protocol::Http1(h1) => { HttpGetter::H1(h1.getter()) }
        }
    }


    #[cfg(all(feature = "use_only_http1", not(feature = "use_io_uring")))]
    pub unsafe fn get_write_buffer(&mut self) -> &mut BytesMut {
        match &mut self.protocol {
            Protocol::Http1(h) => {
                h.response_buffer
            }
        }
    }
    #[cfg(feature = "use_io_uring")]
    #[cfg(feature = "use_only_http1")]
    pub unsafe fn get_write_buffer(&mut self) -> BytesMut {
        match &mut self.protocol {
            Protocol::Http1(h) => {
                h.response_buffer.unsafe_clone()
            }
        }
    }


    /// getting the full body bytes from stream
    /// this function will make context allocate heap memory for holding bytes together
    /// and not use the same buffer bytes because the buffer would be busy handling another request and
    /// can not be interpreted by the current thread, and also we need to hold the body bytes for you
    /// to the next use
    /// # Note :
    /// this function is generate body bytes in heap and it`s less efficient than using getter() function
    /// but also using getter is much more code you need to write , and also you need to know what are you doing
    /// to make it super efficient
    /// [HttpGetter]
    ///
    /// to use getter you can call
    /// ```shell
    /// context.getter()
    /// ```
    pub async fn get_body_full_bytes(&mut self) -> Result<Option<&Vec<u8>>, WaterErrors<'_>> {
        if self.body_bytes_holder.is_some() {
            return Ok(self.body_bytes_holder.as_ref());
        }

        let max_body = get_server_config().max_request_size;
        #[cfg(feature = "accept_transfer_chunked")]
        {
            if self.is_transfer_chunked() {
                let mut local_budget = BodyBudget::new();
                let mut getter = self.getter();
                let mut full_bytes = Vec::with_capacity(128);
                if let Chunked(IBodyChunks::Chunked(mut chunk_reader))
                    = getter.get_body_by_mechanism(ParsingBodyMechanism::ChunkedTransferEncoding).await {
                    let handling_chunk = chunk_reader.on_chunk_detected(
                        |_chunk, data| {
                            if full_bytes.len().saturating_add(data.len()) > max_body {
                                return Err(());
                            }
                            if !local_budget.try_reserve(data.len()) {
                                return Err(());
                            }
                            full_bytes.extend_from_slice(data);
                            Ok(None)
                        }
                    ).await;
                    if handling_chunk.is_err() { return Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST)); }
                    self.context_accessories.body_budget.absorb(local_budget);
                    self.body_bytes_holder = Some(full_bytes);
                    return Ok(self.body_bytes_holder.as_ref());
                }
            }
        }

        let mut local_budget = BodyBudget::new();
        let mut getter = self.getter();


        let puller = getter.get_body_by_mechanism(
            ParsingBodyMechanism::JustBytes
        ).await;
        match puller {
            Chunked(chunks) => {
                if let IBodyChunks::Bytes(mut puller) = chunks {
                    let mut bytes = vec![];
                    if let Ok(()) = puller.on_chunk(
                        |c| {
                            if bytes.len().saturating_add(c.len()) > max_body {
                                return Err(());
                            }
                            if !local_budget.try_reserve(c.len()) {
                                return Err(());
                            }
                            bytes.extend_from_slice(c);
                            return Ok(());
                        }
                    ).await {
                        self.context_accessories.body_budget.absorb(local_budget);
                        self.body_bytes_holder = Some(bytes);
                        return Ok(self.body_bytes_holder.as_ref());
                    }
                }
            }
            FullBody(body) => {
                if let IBody::Bytes(body_bytes) = body {
                    #[cfg(feature = "debugging")]
                    {
                        tracing::debug!("binary body bytes [] {:?}",String::from_utf8_lossy(body_bytes));
                    }
                    if body_bytes.len() > 4096 && !local_budget.try_reserve(body_bytes.len()) {
                        return Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST));
                    }
                    let owned = body_bytes.to_vec();
                    self.context_accessories.body_budget.absorb(local_budget);
                    self.body_bytes_holder = Some(owned);

                    return Ok(self.body_bytes_holder.as_ref());
                }
                return Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST));
            }
            ParsingBodyResults::None => { return Ok(None); }
            ParsingBodyResults::Err(_) => {
                return
                    Err(
                        WaterErrors::Server(ServerError::HANDLING_INCOMING_BODY_ERROR)
                    );
            }
        }
        return Err(WaterErrors::Server(ServerError::HANDLING_INCOMING_BODY_ERROR));
    }
    pub fn is_transfer_chunked(&self)->bool{
        match &self.protocol {
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            Protocol::Http2(h2) => {
                h2.request_batch
                    .0
                    .headers()
                    .get("Transfer-Encoding")
                    .and_then(|c| c.to_str().ok())
                    .map(|c| contains_ignore_ascii_case(c, "chunked"))
                    .unwrap_or(false)
            }
            Protocol::Http1(h) => {
                h.request.headers().chunked
            }
        }
    }

    /// Returns the full request body, reading any missing part from the connection.
    ///
    /// The body is buffered in memory, so later calls return it without
    /// reading from the network again.
    ///
    /// # Returns
    /// - `Some(Ok(body))`: the body was read successfully.
    /// - `Some(Err(_))`: the body exceeds `MAX_BODY`, the read failed, or the
    ///   HTTP/1 client disconnected before sending all of it.
    /// - `None`: HTTP/1 only, when `content_length()` returns `None`.
    ///   Chunked bodies are not decoded here.
    ///
    /// # Cancel safety
    /// For HTTP/1, partial data stays in `body_reading_buffer`, so a later call
    /// can resume (assuming `read_len` is cancel safe). For HTTP/2, dropping the
    /// future midway loses the chunks already received.
    pub async fn get_body_bytes_ef(&mut self) -> Option<Result<&'_ [u8], WaterErrors<'_>>> {
        let max_body: usize = get_server_config().max_request_size; // 2 MiB
        let bad = || Some(Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST)));

        #[cfg(feature = "accept_transfer_chunked")]
        {
            if self.is_transfer_chunked() {
                let mut local_budget = BodyBudget::new();
                let mut getter = self.getter();
                let mut full_bytes = Vec::with_capacity(128);
                if let Chunked(IBodyChunks::Chunked(mut chunk_reader))
                    = getter.get_body_by_mechanism(ParsingBodyMechanism::ChunkedTransferEncoding).await {
                    let handling_chunk = chunk_reader.on_chunk_detected(
                        |_chunk, data| {
                            if full_bytes.len().saturating_add(data.len()) > max_body {
                                return Err(());
                            }
                            if !local_budget.try_reserve(data.len()) {
                                return Err(());
                            }
                            full_bytes.extend_from_slice(data);
                            Ok(None)
                        }
                    ).await;
                    if handling_chunk.is_err() { return bad(); }
                    self.context_accessories.body_budget.absorb(local_budget);
                    self.body_bytes_holder = Some(full_bytes);
                    return Some(Ok(self.body_bytes_holder.as_ref().unwrap()));
                }
            }
        }
        match &mut self.protocol {
            Protocol::Http1(context) => {
                let content_length = context.content_length()?.clone();
                if content_length > max_body {
                    return bad();
                }
                // Bytes already received along with the request headers.
                let left_bytes: &'a [u8] = context.left_bytes;
                // Must be cleared between requests on the same connection.
                let bf = &mut context.body_reading_buffer;

                if bf.is_empty() {
                    // Fast path: the whole body is already here, so no copy is needed.
                    if left_bytes.len() >= content_length {
                        return Some(Ok(&left_bytes[..content_length]));
                    }
                    if content_length > 4096 && !self.context_accessories.body_budget.try_reserve(content_length) {
                        return bad();
                    }
                    // Keep the part we have, with room for the rest.
                    bf.reserve(content_length);
                    bf.extend_from_slice(left_bytes);
                }

                // One read may return only part of the body, so loop until complete.
                while bf.len() < content_length {
                    // Never read past this body, so the next pipelined request stays in the socket.
                    let rem = content_length - bf.len();
                    match bf.read_len(context.stream, rem as u64).await {
                        // Ok(0) means the client closed the connection early.
                        Ok(0) | Err(_) => return bad(),
                        Ok(_) => {}
                    }
                }
                Some(Ok(&context.body_reading_buffer[..content_length]))
            }
            #[cfg(not(feature = "use_only_http1"))]
            Protocol::Http2(context) => {
                // Read the stream only once; later calls use the cached bytes.
                if self.body_bytes_holder.is_none() {
                    let body = context.request_batch.0.body_mut();
                    let mut data = Vec::new();

                    // Collect DATA frames until the client finishes the stream.
                    while let Some(chunk) = body.data().await {
                        let Ok(chunk) = chunk else { return bad(); };
                        // Check the size before appending.
                        if data.len() + chunk.len() > max_body {
                            return bad();
                        }
                        if !self.context_accessories.body_budget.try_reserve(chunk.len()) {
                            return bad();
                        }
                        data.extend_from_slice(&chunk);
                        // Give the capacity back so the client can keep sending.
                        if body.flow_control().release_capacity(chunk.len()).is_err() {
                            return bad();
                        }
                    }
                    self.body_bytes_holder = Some(data);
                }
                self.body_bytes_holder.as_deref().map(Ok)
            }
        }
    }


    /// Returns the full request body, decompressed when the client compressed it.
    ///
    /// - Reads the `Content-Encoding` header and loads the whole body into memory
    ///   (see [`Self::get_body_full_bytes`]).
    /// - If the header names a supported algorithm
    ///   (`zstd`, `br`, `gzip`, `deflate`, `lz4`, `bzip2`, `snappy`),
    ///   the body is decoded and returned as [`Cow::Owned`].
    /// - If there is no `Content-Encoding` header, or it names an algorithm we don't know,
    ///   the original body is returned as [`Cow::Borrowed`] (no copy).
    ///
    /// # Returns
    /// - `Ok(None)` when the request has no body.
    /// - `Ok(Some(Cow))` with the decoded body, or the original body when it was not encoded.
    /// - `Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST))` when the header says the body
    ///   is encoded but decoding fails (corrupt data, wrong algorithm, or the decoded output
    ///   exceeds the decoder's size limit).
    /// - Any error from [`Self::get_body_full_bytes`], for example when reading the body fails.
    ///
    /// # Notes
    /// - The stored body is never modified, so it is safe to call this more than once.
    ///   Each call on an encoded body decodes it again.
    /// - Decoding is capped by the [`ContentDecoder`] max size, which protects against
    ///   decompression bombs.
    pub async fn get_body_full_bytes_encoded_or_original(&mut self) -> Result<Option<Cow<'_, [u8]>>, WaterErrors<'_>> {
        // owned logic, so nothing keeps `self` borrowed
        let logic = self.get_from_headers("Content-Encoding")
            .and_then(|c| ContentDecoder::detect(c.as_ref()));

        // Acquire the decode slot and reject oversized compressed bodies BEFORE buffering.
        let _decode_guard = if logic.is_some() {
            if self.content_length().is_some_and(|&cl| cl > crate::server::encoding::DEFAULT_MAX_DECODED_SIZE) {
                return Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST));
            }
            Some(crate::server::encoding::DecodeGuard::acquire()
                .ok_or(WaterErrors::Http(HttpStatusCode::BAD_REQUEST))?)
        } else {
            None
        };

        let data = match self.get_body_full_bytes().await? {
            None => return Ok(None),
            Some(d) => d,
        };

        match logic {
            // not encoded (or unknown algorithm): hand back the original bytes
            None => Ok(Some(Cow::Borrowed(data.as_slice()))),
            Some(logic) => match ContentDecoder::new(data, logic).decode_guarded() {
                Some(decoded) => Ok(Some(Cow::Owned(decoded))),
                None => Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST)),
            },
        }
    }

    /// getting body as multipart but in efficient way with zero allocation
    pub async fn get_body_as_multipart_ef(&mut self,
                                          callback: impl for<'f> FnMut(&'f MultiPartFormDataField<'f>, &'f [u8], bool) -> FieldCallBackResult<'f>,
    ) -> Result<(), ()> {
        let mut getter = self.getter();
        let body = getter.get_body_by_mechanism(
            ParsingBodyMechanism::FormData
        ).await;

        match body {
            Chunked(IBodyChunks::FormData(mut data)) => {
                data.on_field_detected(callback).await
                    .map_err(|_| ())?;
            }
            _ => {}
        }
        Err(())
    }


    /// Iterates over all request headers for the active HTTP protocol and invokes
    /// `fun` with each header's name (as `&str`) and raw value (as `&[u8]`).
    ///
    /// Note: Although the function is `async`, it currently performs no `.await`
    /// points, and `fun` is invoked synchronously for each header.
    pub fn headers_for_each(&self, mut fun: impl FnMut(&str, &[u8])) {
        match &self.protocol {
            // HTTP/1.x: read parsed header lines and pass each key/value pair to `fun`.
            Protocol::Http1(h) => {
                let h = h.request.headers();
                let lines = h.lines();
                lines.iter().for_each(|l| {
                    let key = l.key;
                    let value = l.value.as_bytes();
                    fun(key, value)
                });
            }
            // HTTP/2: only compiled when HTTP/2 support is enabled by feature flags.
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            Protocol::Http2(c) => {
                let h = c.request_batch.0.headers();
                h.iter().for_each(|(k, v)| {
                    // Normalize header name to &str and pass raw bytes for the value.
                    let name = k.as_str();
                    let value = v.as_bytes();
                    fun(name, value)
                });
            }
        }
    }




    /// for getting the body parsed as [Deserialize] json struct
    pub async fn get_body_as_json<'b, V: Deserialize<'b>>(&mut self) -> Result<V, serde_json::Error> {
        let body = self.get_body_full_bytes().await;
        match body {
            Ok(Some(data)) => {
                let res = serde_json::from_slice(
                    unsafe {
                        (data.as_ref() as *const [u8]).as_ref().unwrap()
                    }
                );
                return res;
            }
            _ => { Err(serde_json::Error::custom("can not retrieve incoming body bytes")) }
        }
    }


    /// getting body as multipart form data [FormDataAll]
    pub async fn get_body_as_multipart(&mut self) -> Result<FormDataAll, WaterErrors<'_>> {
        let mut body = self.getter();
        let body = body.get_body_by_mechanism(
            ParsingBodyMechanism::FormData
        ).await;
        match body {
            Chunked(a) => {
                if let IBodyChunks::FormData(data) = a {
                    if let Ok(data) = data.to_form_data_all().await {
                        return Ok(data);
                    }
                }
            }
            FullBody(f) => {
                if let IBody::MultiPartFormData(data) = f {
                    return Ok(data);
                }
            }
            _ => {}
        };

        return Err(
            WaterErrors::Http(HttpStatusCode::BAD_REQUEST)
        );
    }


    #[cfg(not(feature = "enable_dynamic_body_cache"))]
    #[inline(always)]
    /// returning dynamic trait that would be for getting values from body using
    /// keys
    pub async fn get_body_map(&mut self) -> Result<DynamicBodyMap, WaterErrors<'_>> {
        let mut getter = self.getter();
        match getter.get_body().await {
            Chunked(bo) => {
                match bo {
                    IBodyChunks::FormData(mut multipart_form) => {
                        let mut fu = FormDataAll::new();
                        if multipart_form.on_field_detected(
                            |field, data, _is_last| {
                                fu.push(field, data);
                                Ok(None)
                            }
                        ).await.is_ok() {
                            return Ok(DynamicBodyMap::FormField(fu));
                        }
                    }

                    _ => {}
                }
            }

            FullBody(full_body) => {
                match full_body {
                    IBody::MultiPartFormData(data) => {
                        return Ok(DynamicBodyMap::FormField(data));
                    }
                    IBody::XWWWFormUrlEncoded(data) => {
                        return Ok(DynamicBodyMap::Xww(
                            HeapXWWWFormUrlEncoded::new(
                                &data
                            )
                        ));
                    }
                    _ => {}
                }
            }
            _ => {}
        };
        Err::<DynamicBodyMap, WaterErrors<'_>>(
            WaterErrors::Http(
                HttpStatusCode::BAD_REQUEST
            )
        )
    }


    #[cfg(feature = "enable_dynamic_body_cache")]
    #[inline(always)]
    /// returning dynamic trait that would be for getting values from body using
    /// keys
    pub async fn get_body_map<'v>(
        &'v mut self,
    ) -> Result<&'v DynamicBodyMap, WaterErrors<'v>> {
        if self.context_accessories.cached_body.is_none() {
            let mut getter = self.getter();

            let body = match getter.get_body().await {
                Chunked(bo) => match bo {
                    IBodyChunks::FormData(mut multipart_form) => {
                        let mut fu = FormDataAll::new();

                        if multipart_form
                            .on_field_detected(|field, data, _is_last| {
                                fu.push(field, data);
                                Ok(None)
                            })
                            .await
                            .is_ok()
                        {
                            DynamicBodyMap::FormField(fu)
                        } else {
                            return Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST));
                        }
                    }

                    _ => {
                        return Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST));
                    }
                },

                FullBody(full_body) => match full_body {
                    IBody::MultiPartFormData(data) => {
                        DynamicBodyMap::FormField(data)
                    }

                    IBody::XWWWFormUrlEncoded(data) => {
                        DynamicBodyMap::Xww(
                            HeapXWWWFormUrlEncoded::new(&data)
                        )
                    }

                    _ => {
                        return Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST));
                    }
                },

                _ => {
                    return Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST));
                }
            };

            self.context_accessories.cached_body = Some(body);
        }

        Ok(self.context_accessories.cached_body.as_ref().unwrap())
    }


    /// this function return the original data on the request buffer on memory ,and
    /// it is very fast and memory safe function ,and it has zero allocation for data
    pub fn get_from_headers_as_bytes(&self, key: &str) -> Option<&[u8]> {
        match &self.protocol {
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            Protocol::Http2(h2) => {
                return h2.get_from_headers(key);
            }
            Protocol::Http1(h1) => {
                h1.request.headers().get_as_bytes(key)
            }
        }
    }


    #[cfg(feature = "use_only_http1")]
    #[inline]
    pub fn get_from_headers_as_header_value(&self, key: &str) -> Option<&HeaderValue<'a>> {
        match &self.protocol {
            Protocol::Http1(h1) => {
                h1.request.headers().get(key)
            }
            // _=>{None}
        }
    }

    /// this function just convert the bytes that come from [self.get_from_headers]
    /// to `Cow<'_,str>`
    ///  return [`Cow<'_,str>`]
    ///
    /// please note that rust could allocate new memory for holding [Cow] when it`s converted
    /// from clean bytes
    pub fn get_from_headers(&self, key: &str) -> Option<Cow<'_, str>> {
        if let Some(data) = self.get_from_headers_as_bytes(key) {
            return Some(String::from_utf8_lossy(data));
        }
        None
    }


    /// getting content body length if request has body it will return [usize] as content length
    /// else it's returning [None]
    pub fn content_length(&mut self) -> Option<&usize> {
        match &mut self.protocol {
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            Protocol::Http2(h2) => {
                h2.content_length()
            }
            Protocol::Http1(h1) => {
                h1.content_length()
            }
        }
    }

    // pub (crate) fn total_h1_request_headers_size(&self)->usize{
    //     match &self.protocol {
    //         Protocol::Http2(_) => {panic!("not supported in http2")}
    //         Protocol::Http1(h1) => {h1.request.get_total_headers_length()}
    //     }
    // }
    /// getting sender for sending all types of data to client
    pub fn sender(&mut self) -> HttpSender<'_, 'a, HEADERS_COUNT, PATH_QUERY_COUNT> {
        return match &mut self.protocol {
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            Protocol::Http2(h2) => {
                HttpSender::H2(Http2Sender::new(h2, &mut self.context_accessories))
            }
            Protocol::Http1(h1) => {
                HttpSender::H1(Http1Sender::new(h1, &mut self.context_accessories))
            }
        };
    }

    #[inline]
    pub fn set_headers_interceptor(&mut self, status: HeaderInterceptorApplyFor, interceptor: HeaderInterceptorFunction<HEADERS_COUNT, PATH_QUERY_COUNT>) {
        self.context_accessories.initial_interceptor = Some((status, interceptor));
    }

    /// for setting Date header in http response with the current timestamp efficiently
    pub fn set_date_header(&mut self) {
        #[cfg(not(feature = "never_send_date_header"))]
        {
            let mut sender = self.sender();
            let date = httpdate::fmt_http_date(std::time::SystemTime::now());
            sender.set_header_ef("Date", date);
        }
    }

    // pub(crate)  fn h1_response_buffer(&mut self,)->Result<&mut BytesMut,()>{
    //     match &mut self.protocol {
    //         Protocol::Http2(_) => {Err(())}
    //         Protocol::Http1(h1) => {
    //             Ok(h1.response_buffer)
    //         }
    //     }
    // }
    //
    // pub(crate)  fn h1_stream(&mut self,)->Result<&mut HttpStream,()>{
    //     match &mut self.protocol {
    //         Protocol::Http2(_) => {Err(())}
    //         Protocol::Http1(h1) => {
    //             Ok(h1.stream)
    //         }
    //     }
    // }

    /// for sending [`&str`] values to the client
    pub async fn send_str(&mut self, value: &'static str) -> Result<(), ()> {
        let mut sender = self.sender();
        sender.send_status_code(HttpStatusCode::OK);
        sender.send_str(value).await
    }

    /// for sending back status code as final response
    #[inline(always)]
    /// for sending back status code as final response
    pub async fn send_status_code_as_final_response(&mut self, status: HttpStatusCode) {
        let mut sender = self.sender();
        sender.send_status_code(status);
        _ = sender.send_data_as_final_response(ResponseData::Str("")).await;
    }


    /// for sending html text
    /// this function is basically set the content type of http response to text/html
    /// to let the browsers or the client knows what is coming
    pub async fn send_html_text(&mut self, value: &str) -> Result<(), ()> {
        let mut sender = self.sender();
        sender.send_status_code(HttpStatusCode::OK);
        sender.set_header("Content-Type", "Text/html");
        sender.send_data_as_final_response(ResponseData::Slice(value.as_bytes())).await
    }

    /// for sending json data
    pub async fn send_json(&mut self, json: &impl Serialize) -> serde_json::Result<()> {
        let mut sender = self.sender();
        sender.send_status_code(HttpStatusCode::OK);
        return sender.send_json(json).await;
    }


    /// for sending normal str data without static lifetime
    pub async fn send_string_slice(&mut self, value: &str) -> Result<(), ()> {
        let mut sender = self.sender();
        sender.send_status_code(HttpStatusCode::OK);
        sender.send_data_as_final_response(
            ResponseData::Slice(value.as_bytes())
        ).await
    }


    #[inline(always)]
    pub async fn redirect_back(&mut self) -> Result<(), ()> {
        let path = self.path().to_string();
        return self.redirect(&path).await;
    }

    /// for returning redirect response to the client
    pub async fn redirect(&mut self, url: &str) -> Result<(), ()> {
        let mut sender = self.sender();
        sender.send_status_code(HttpStatusCode::SEE_OTHER);
        sender.set_header("Location", url);
        sender.send_data_as_final_response(ResponseData::Slice(&[])).await
    }

    #[inline(always)]
    /// for returning redirect response to the client with specific status code
    pub async fn redirect_with_status(&mut self, url: &str, status: HttpStatusCode) -> Result<(), ()> {
        let mut sender = self.sender();
        sender.send_status_code(status);
        sender.set_header_ef("Location", url.as_bytes());
        sender.send_data_as_final_response(ResponseData::Slice(&[])).await
    }


    /// for sending files
    /// this function auto support for sending videos
    pub async fn send_file(&mut self, file: FileRSender<'_>) -> SendingFileResults {
        let mut sender = self.sender();
        let res = sender.send_file(file).await;
        if matches!(res, SendingFileResults::RangesNotSatisfied) {
            _ = self
                .send_status_code_as_final_response(HttpStatusCode::RANGE_NOT_SATISFIABLE)
                .await;
        }
        res
    }


    /// getting the path from incoming request
    pub fn path(&self) -> &str {
        match &self.protocol {
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            Protocol::Http2(h2) => {
                let ref request = h2.request_batch.0;
                request.uri().path()
            }
            Protocol::Http1(h1) => {
                h1.request.path()
            }
        }
    }


    /// getting incoming request method
    pub fn method(&self) -> &str {
        match &self.protocol {
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            Protocol::Http2(h2) => {
                let ref request = h2.request_batch.0;
                request.method().as_str()
            }
            Protocol::Http1(h1) => {
                h1.request.method()
            }
        }
    }


    /// getting from path generic injected parameters
    /// like <http://example.com/test/{id}>
    /// here id is a generic parameter
    pub fn get_from_path_params(&self, key: &str) -> Option<&'a str> {
        let v = unsafe { &*self.path_params_map.get() };
        if let Some(p) = v {
            return p.get(key);
        }
        None
    }


    /// getting data from path query
    ///
    /// like <http://example.com/test?id=1>
    /// here you can get id value using this method
    #[inline(always)]
    pub fn get_from_path_query(&self, key: &str) -> Option<Cow<'_, str>> {
        match &self.protocol {
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            Protocol::Http2(h2) => h2
                .request_batch
                .0
                .uri()
                .query()?
                .rsplit('&')
                .filter_map(|pair| pair.split_once('='))
                .find(|(k, _)| *k == key)
                .map(|(_, v)| Cow::Borrowed(v)),

            Protocol::Http1(h1) => h1.request.get_from_path_query(key).map(Cow::Borrowed),
        }
    }

    /// All query pairs in request order, borrowed from the request.
    /// Repeated keys are kept, and a key without `=` gets an empty value.
    /// Values are not percent-decoded.
    #[inline]
    pub fn path_query_pairs(&self) -> impl Iterator<Item = (&str, &str)> {
        let query: &str = match &self.protocol {
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            Protocol::Http2(h2) => h2.request_batch.0.uri().query().unwrap_or(""),

            Protocol::Http1(h1) => h1
                .request
                .path()
                .split_once('?')
                .map_or("", |(_, q)| q),
        };

        query
            .split('&')
            .filter(|pair| !pair.is_empty())
            .map(|pair| pair.split_once('=').unwrap_or((pair, "")))
    }

    #[inline(always)]
    pub(crate) async fn serve_ef(
        &mut self,
        matcher: Matcher<H, SHARED, HEADERS_COUNT, PATH_QUERY_COUNT>,
    ) -> ServingRequestResults
    {
        #[cfg(feature = "apply_serving_request_timeout")]
        {
            let timeout_secs = crate::server::get_server_config().max_request_timeout_in_seconds;
            let duration = std::time::Duration::from_secs(timeout_secs);
            match tokio::time::timeout(duration, self.serve_ef_inner(matcher)).await {
                Ok(result) => return result,
                Err(_) => {
                    #[cfg(feature = "debugging")]
                    {
                        println!("serve_ef: request timed out after {}s", timeout_secs);
                    }
                    return ServingRequestResults::Done;
                }
            }
        }

        #[cfg(not(feature = "apply_serving_request_timeout"))]
        self.serve_ef_inner(matcher).await
    }


    #[inline(always)]
    pub fn method_kind(&self) -> HttpMethod {
        match &self.protocol {
            #[cfg(not(any(feature = "use_only_http1", feature = "use_io_uring")))]
            Protocol::Http2(h2) => {
                HttpMethod::from_bytes(h2.request_batch.0.method().as_str().as_bytes())
            }
            // already worked out by the parser
            Protocol::Http1(h1) => h1.request.method_kind(),
        }
    }

    #[inline(always)]
    async fn serve_ef_inner(
        &mut self,
        matcher: Matcher<H, SHARED, HEADERS_COUNT, PATH_QUERY_COUNT>,
    ) -> ServingRequestResults
    {
        if matches!(
       self.method_kind(),
       HttpMethod::Other | HttpMethod::Connect | HttpMethod::Trace
        ) {
            self.send_status_code_as_final_response(HttpStatusCode::NOT_IMPLEMENTED).await;
            return ServingRequestResults::Done;
        }
        let incoming_method = self.method();
        // `self.protocol` is immutable for the lifetime of `HttpContext<'a, ...>`,
        // so borrowing `path` as `'a` avoids allocating `String`s for dynamic route params.
        let path: &'a str = unsafe { &*(self.path() as *const str) };
        let r = matcher.match_path(incoming_method, path);
        if let Some((holder, param)) = r {
            if let Some(p) = param {
                let path_params_cell = unsafe { &mut *self.path_params_map.get() };
                *path_params_cell = Some(p);
            }

            // Extract raw pointers to the data while we still have the borrow
            let middlewares_ptr = holder.father_middlewares.as_ptr();
            let middlewares_len = holder.father_middlewares.len();
            let handler = holder.func;
            #[cfg(feature = "lazy_response")]
                let interceptors_ptr = holder.father_interceptors.as_ptr();
            #[cfg(feature = "lazy_response")]
                let interceptors_len = holder.father_interceptors.len();
            #[cfg(feature = "lazy_response")]
                let apply_interceptors = holder.controller.apply_parents_interceptors;
            // Drop the borrow by ending the scope
            let _ = r;
            // Now reconstruct the slice from raw pointer
            // SAFETY: The middleware slice is part of the controller which is 'static,
            // so it's guaranteed to outlive this function call
            if holder.controller.apply_parents_middlewares {
                let middlewares = unsafe {
                    std::slice::from_raw_parts(middlewares_ptr, middlewares_len)
                };

                // middleware chain
                for m in middlewares {
                    match m(self).await {
                        MiddlewareResult::Pass => continue,
                        MiddlewareResult::Stop => return ServingRequestResults::Done,
                    }
                }
            }
            handler(self).await;
            #[cfg(feature = "lazy_response")]
            {
                if apply_interceptors {
                    let interceptors = unsafe {
                        std::slice::from_raw_parts(interceptors_ptr, interceptors_len)
                    };

                    for interceptor in interceptors {
                        interceptor(self).await;
                    }
                }

                if let Some(response) = self.lazy_response.take() {
                    let mut sender = self.sender();
                    sender.send_status_code(response.http_status_code.clone());
                    _ = (&response.headers).iter().for_each(|(k, v)| {
                        sender.set_header(k, v);
                    });
                    if sender.send_data_as_final_response(
                        ResponseData::Slice(&response.response_data)
                    ).await.is_err() {
                        return ServingRequestResults::Stop;
                    }
                }
            }
            return ServingRequestResults::Done;
        }
        #[cfg(feature = "debugging")]
        {
            println!("Not Found incoming path {:?}", path);
        }
        self.send_status_code_as_final_response(HttpStatusCode::NOT_FOUND).await;

        ServingRequestResults::Done
    }
}


#[cfg(all(unix, not(feature = "use_tokio_send"), not(feature = "use_io_uring")))]
pub(crate) struct PlainTcpStream(pub(crate) tokio::io::unix::AsyncFd<std::net::TcpStream>);

#[cfg(all(unix, not(feature = "use_tokio_send"), not(feature = "use_io_uring")))]
impl PlainTcpStream {
    #[inline(always)]
    pub(crate) fn from_tokio(stream: TcpStream) -> std::io::Result<Self> {
        let std_stream = stream.into_std()?;
        Ok(Self(tokio::io::unix::AsyncFd::new(std_stream)?))
    }

    #[inline(always)]
    pub(crate) fn from_std(stream: std::net::TcpStream) -> std::io::Result<Self> {
        Ok(Self(tokio::io::unix::AsyncFd::new(stream)?))
    }

    #[inline(always)]
    pub(crate) fn into_std(self) -> std::io::Result<std::net::TcpStream> {
        Ok(self.0.into_inner())
    }

    #[inline(always)]
    pub(crate) fn try_write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        use std::io::Write;
        self.0.get_mut().write(buf)
    }

    #[inline(always)]
    pub(crate) fn try_io<R>(
        &self,
        interest: tokio::io::Interest,
        f: impl FnOnce() -> std::io::Result<R>,
    ) -> std::io::Result<R> {
        self.0.try_io(interest, |_| f())
    }

    #[inline(always)]
    pub(crate) async fn writable(&self) -> std::io::Result<()> {
        let _guard = self.0.writable().await?;
        Ok(())
    }

    #[inline(always)]
    pub(crate) async fn shutdown(&mut self) -> std::io::Result<()> {
        self.0.get_ref().shutdown(std::net::Shutdown::Write)
    }
}

#[cfg(all(unix, not(feature = "use_tokio_send"), not(feature = "use_io_uring")))]
impl std::os::fd::AsRawFd for PlainTcpStream {
    #[inline(always)]
    fn as_raw_fd(&self) -> std::os::fd::RawFd {
        self.0.get_ref().as_raw_fd()
    }
}

#[cfg(all(unix, not(feature = "use_tokio_send"), not(feature = "use_io_uring")))]
impl AsyncRead for PlainTcpStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        use std::io::Read;
        loop {
            let mut guard = match self.0.poll_read_ready_mut(cx) {
                Poll::Ready(Ok(guard)) => guard,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Pending => return Poll::Pending,
            };
            let dst = buf.initialize_unfilled();
            let dst_len = dst.len();
            match guard.get_inner_mut().read(dst) {
                Ok(n) => {
                    buf.advance(n);
                    if n > 0 && n < dst_len {
                        guard.clear_ready();
                    }
                    return Poll::Ready(Ok(()));
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    guard.clear_ready();
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Poll::Ready(Err(e)),
            }
        }
    }
}

#[cfg(all(unix, not(feature = "use_tokio_send"), not(feature = "use_io_uring")))]
impl AsyncWrite for PlainTcpStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        use std::io::Write;
        loop {
            let mut guard = match self.0.poll_write_ready_mut(cx) {
                Poll::Ready(Ok(guard)) => guard,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Pending => return Poll::Pending,
            };
            match guard.get_inner_mut().write(buf) {
                Ok(n) => return Poll::Ready(Ok(n)),
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    guard.clear_ready();
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Poll::Ready(Err(e)),
            }
        }
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(self.0.get_ref().shutdown(std::net::Shutdown::Write))
    }
}

pub(crate) enum HttpStream {
    #[cfg(all(feature = "support_tls", not(feature = "use_io_uring")))]
    AsyncSecure(Box<tokio_rustls::server::TlsStream<TcpStream>>),
    #[cfg(all(feature = "support_tls", feature = "use_io_uring"))]
    AsyncSecure(Box<crate::server::tls::UringTlsStream>),
    #[cfg(all(unix, not(feature = "use_tokio_send"), not(feature = "use_io_uring")))]
    Async(PlainTcpStream),
    #[cfg(all(not(feature = "use_io_uring"), not(all(unix, not(feature = "use_tokio_send")))))]
    Async(TcpStream),
    #[cfg(feature = "use_io_uring")]
    Async(tokio_uring::net::TcpStream),
}

impl HttpStream {
    #[cfg(not(feature = "use_io_uring"))]
    #[inline(always)]
    pub(crate) fn from_tokio_tcp(stream: TcpStream) -> Self {
        #[cfg(all(unix, not(feature = "use_tokio_send"), not(feature = "use_io_uring")))]
        {
            HttpStream::Async(PlainTcpStream::from_tokio(stream).expect("AsyncFd::new failed"))
        }
        #[cfg(not(all(unix, not(feature = "use_tokio_send"), not(feature = "use_io_uring"))))]
        {
            HttpStream::Async(stream)
        }
    }
    #[cfg(not(feature = "use_io_uring"))]
    pub fn poll_read<'a>(
        &'a mut self,
        reading_buffer: &'a mut BytesMut,
    ) -> PollFn<impl FnMut(&mut Context<'_>) -> Poll<Result<usize, ()>> + 'a> {
        std::future::poll_fn(move |cx| {
            match self {
                #[cfg(all(feature = "support_tls", not(feature = "use_io_uring")))]
                HttpStream::AsyncSecure(s) => {
                    let stream = Pin::new(s.as_mut());
                    let mut buf = ReadBuf::new(reading_buffer.chunk_mut());
                    match stream.poll_read(cx, &mut buf) {
                        Poll::Ready(Ok(_)) => {
                            let n = buf.filled().len();
                            Poll::Ready(Ok(n))
                        }
                        Poll::Ready(Err(_)) => Poll::Ready(Err(())),
                        Poll::Pending => Poll::Pending,
                    }
                }
                HttpStream::Async(s) => {
                    let stream = Pin::new(s);
                    let mut buf = ReadBuf::new(reading_buffer.chunk_mut());
                    match stream.poll_read(cx, &mut buf) {
                        Poll::Ready(Ok(_)) => {
                            let n = buf.filled().len();
                            Poll::Ready(Ok(n))
                        }
                        Poll::Ready(Err(_)) => Poll::Ready(Err(())),
                        Poll::Pending => Poll::Pending,
                    }
                }
            }
        })
    }

    // #[cfg(feature = "use_io_uring")]
    // pub fn poll_read<'a>(
    //     &'a mut self,
    //     reading_buffer: &'a mut BytesMut
    // ) -> Option<Result<usize, ()>> {
    //     use futures::FutureExt;
    //
    //     let f = std::future::poll_fn(|cx|{
    //         match self {
    //             #[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
    //             HttpStream::AsyncSecure(_) => {todo!()}
    //             HttpStream::Async(s) => {
    //                 match s.read(unsafe{reading_buffer.unsafe_clone()}).poll(cx) {
    //                     Poll::Ready((r,_)) => {
    //                         match r {
    //                             Ok(r) => {Poll::Ready(Ok(r))}
    //                             Err(_) => {Poll::Ready(Err(()))}
    //                         }
    //                     }
    //                     Poll::Pending => {
    //                         Poll::Pending
    //                     }
    //                 }
    //             }
    //         }
    //     });
    //     let a = f.now_or_never();
    //     a
    // }

    #[cfg(not(feature = "use_io_uring"))]
    #[inline(always)]
    pub async fn read(&mut self, buf: &mut BytesMut) -> Result<usize, std::io::Error> {
        match self {
            #[cfg(all(feature = "support_tls", not(feature = "use_io_uring")))]
            HttpStream::AsyncSecure(s) => {
                s.read(buf.chunk_mut()).await
            }
            HttpStream::Async(s) => {
                #[cfg(not(feature = "use_io_uring"))]
                return s.read(buf.chunk_mut()).await;
                #[cfg(feature = "use_io_uring")]
                    let (r, _) = s.read(unsafe { buf.unsafe_clone() }).await;
                #[cfg(feature = "use_io_uring")]
                r
            }
        }
    }
}


#[cfg(not(feature = "use_io_uring"))]
impl AsyncWrite for HttpStream {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        match self.get_mut() {
            #[cfg(all(feature = "support_tls", not(feature = "use_io_uring")))]
            HttpStream::AsyncSecure(stream) => Pin::new(stream.as_mut()).poll_write(cx, buf),
            HttpStream::Async(stream) => Pin::new(stream).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            #[cfg(all(feature = "support_tls", not(feature = "use_io_uring")))]
            HttpStream::AsyncSecure(stream) => Pin::new(stream.as_mut()).poll_flush(cx),
            HttpStream::Async(stream) => Pin::new(stream).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            #[cfg(all(feature = "support_tls", not(feature = "use_io_uring")))]
            HttpStream::AsyncSecure(stream) => Pin::new(stream.as_mut()).poll_shutdown(cx),
            HttpStream::Async(stream) => Pin::new(stream).poll_shutdown(cx),
        }
    }
}

#[cfg(not(feature = "use_io_uring"))]
impl AsyncRead for HttpStream {
    fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            #[cfg(all(feature = "support_tls", not(feature = "use_io_uring")))]
            HttpStream::AsyncSecure(stream) => {
                Pin::new(stream.as_mut()).poll_read(cx, buf)
            }
            HttpStream::Async(stream) => {
                Pin::new(stream).poll_read(cx, buf)
            }
        }
    }
}

/// defining http1 implementations for request context
#[doc(hidden)]
pub struct Http1Context<'a, const HEADERS_COUNT: usize
    , const PATH_QUERY_COUNT: usize> {
    pub request: IncomingRequest<'a, HEADERS_COUNT, PATH_QUERY_COUNT>,
    pub(crate) stream: &'a mut HttpStream,
    pub(crate) body_reading_buffer: &'a mut BodyReadingBuffer,

    #[cfg(feature = "use_io_uring")]

    pub(crate) response_buffer: BytesMut,
    #[cfg(not(feature = "use_io_uring"))]
    pub(crate) response_buffer: &'a mut BytesMut,
    pub(crate) left_bytes: &'a [u8],
    #[cfg(feature = "accept_transfer_chunked")]
    pub(crate) to_advance: Option<usize>,
}


impl<'a, const HEADERS_COUNT: usize
    , const PATH_QUERY_COUNT: usize> Http1Context<'a, HEADERS_COUNT, PATH_QUERY_COUNT> {
    #[cfg(feature = "use_io_uring")]
    pub(crate) fn new(
        stream: &'a mut HttpStream,
        response_buffer: BytesMut,
        body_reading_buffer: &'a mut BodyReadingBuffer,
        left_bytes: &'a [u8],
        request: IncomingRequest<'a, HEADERS_COUNT, PATH_QUERY_COUNT>,
    ) -> Http1Context<'a, HEADERS_COUNT, PATH_QUERY_COUNT> {
        Self {
            request,
            body_reading_buffer,
            response_buffer,
            stream,
            left_bytes,
            #[cfg(feature = "accept_transfer_chunked")]
            to_advance: None,
        }
    }
    #[cfg(not(feature = "use_io_uring"))]
    pub(crate) fn new(
        stream: &'a mut HttpStream,
        response_buffer: &'a mut BytesMut,
        body_reading_buffer: &'a mut BodyReadingBuffer,
        left_bytes: &'a [u8],
        request: IncomingRequest<'a, HEADERS_COUNT, PATH_QUERY_COUNT>,
    ) -> Http1Context<'a, HEADERS_COUNT, PATH_QUERY_COUNT> {
        Self {
            request,
            body_reading_buffer,
            response_buffer,
            stream,
            left_bytes,
            #[cfg(feature = "accept_transfer_chunked")]
            to_advance: None,
        }
    }


    /// getting content-length if the current request
    #[inline]
    pub fn content_length(&self) -> Option<&usize> {
        self.request.content_length()
    }


    #[inline(always)]
    /// getter is for getting data from incoming request like body and request quires
    pub fn getter<'b>(&'b mut self) -> Http1Getter<'b, 'a, HEADERS_COUNT, PATH_QUERY_COUNT> {
        #[cfg(feature = "accept_transfer_chunked")]
        {
            return Http1Getter {
                body_reading_buffer: self.body_reading_buffer,
                left_bytes: self.left_bytes,
                stream: self.stream,
                request: &mut self.request,
                to_advance_bytes: &mut self.to_advance,
            };
        }

        #[cfg(not(feature = "accept_transfer_chunked"))]
        {
            Http1Getter {
                body_reading_buffer: self.body_reading_buffer,
                left_bytes: self.left_bytes,
                stream: self.stream,
                request: &mut self.request,
            }
        }
    }
}

#[allow(unused)]
pub(crate) enum ServingRequestResults {
    Stop,
    Done,
}




