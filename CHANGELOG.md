## [4.0.10] - 2026-12-02
- update serde and serde_json versions

## [4.0.10] - 2026-12-02

### 🚀 Added

- **Full Request Body Access:** Added `HttpContext::get_body_full_bytes` to read the complete request body, including chunked transfer-encoded bodies.
- **Automatic Request Conflict Handling:** Added `HttpContext::auto_solve_conflicts` so middleware can detect conflicting request framing and send the appropriate error response.

### ⚡ Improved

- **Connection Lifecycle Controls:** Added the `never_close_connections` and `close_if_not_keep_alive` features. By default, connections close when the request includes `Connection: close`; the features provide alternative close policies.
- **Buffer Sizing:** Updated the default buffer sizes for improved request-processing performance.
- **Bounded Byte Pulling:** Updated the bytes puller to return the requested amount without exceeding the available or permitted bytes.

### 🐛 Bug Fixes

- Fixed handling of requests that use `Transfer-Encoding: chunked`.

- **Zero-Copy Async Callback Lifetimes (`FieldCallBackResult<'a>`):** Added lifetime parameter `'a` to `FieldCallBackResult<'a>` and updated `MultipartData::on_field_detected`, `HttpContext::get_body_as_multipart_ef`, and `BodyChunkedReader::on_chunk_detected` to use higher-ranked bounds (`for<'f> FnMut(..., &'f [u8], ...) -> FieldCallBackResult<'f>`). Async callbacks can now borrow incoming field headers and payload slices directly inside `Box::pin(async move { ... })` without copying bytes to satisfy a `'static` bound.
- **Multipart Final-Segment Indicator (`bool`):** Added an `is_final_segment: bool` 3rd parameter to `MultipartData::on_field_detected` and `HttpContext::get_body_as_multipart_ef` callbacks (`(&'f MultiPartFormDataField<'f>, &'f [u8], bool)`), indicating whether the delivered slice is the final segment of the current multipart field.
- **Conditional `Send` Bounds (`use_tokio_send`):** Gated `+ Send` bounds across `FieldCallBackResult<'a>`, `HandlingFormDataFuture`, `FileChunkEditCallback` (`FileRSender`), `CustomEncodingFuture` (`EncodingLogic::Custom`), `hidden_functions_builder!` (`MainHolderType`), and `mini` (`RequestHandler::Fut` / `serve` init future) so `Send` is only required when `use_tokio_send` is enabled.

- **Chunked Stream Callback Borrow Scope (`accept_transfer_chunked`):** Fixed borrow-checker conflicts in `h1_chunk_detecting_on_stream` by scoping `callback(...)` result matching directly so the future result is dropped before advancing/clearing `BodyReadingBuffer` or resetting chunk state.
- **Combined Feature Initialization (`thread_shared_struct` + `lazy_response`):** Fixed `HttpContext::new` failing to compile when both `thread_shared_struct` and `lazy_response` features are enabled together by removing the unreachable fallback struct literal missing `lazy_response`.

---

## [4.0.9] - 2026-11-26

### 🛡️ Security & Safety

- **Body Buffer Overflow Protection:** Added strict enforcement of `max_request_size` against incoming `Content-Length` headers on both HTTP/1 and HTTP/2 paths. Requests declaring a body larger than the configured limit are now rejected immediately — before any body bytes are read — protecting the server from memory exhaustion attacks.

- **Chunked Transfer Size Limiting:** Chunked transfer encoding now tracks total bytes received across all chunks and enforces `max_request_size` in real time. Both H1 stream processing (`h1_chunk_detecting_on_stream`) and H2 frame delivery paths are guarded. Any stream that exceeds the limit is terminated immediately with an error, preventing infinite or oversized chunked payloads from saturating server memory.

- **Request Serving Timeout (`apply_serving_request_timeout`):** New opt-in feature flag that wraps every request handler call with a `tokio::time::timeout`. If a handler exceeds `config.max_request_timeout_in_seconds` (default: 20 seconds), the request is cleanly terminated and the connection is released — ensuring slow or stalled handlers can never permanently hold a worker thread.



### 🚀 Added

- **`apply_serving_request_timeout` Feature Flag:** New optional compile-time feature. When enabled, every call to `serve_ef` is automatically wrapped with `tokio::time::timeout` using `config.max_request_timeout_in_seconds`. The `max_request_timeout_in_seconds` config field is only compiled in when this feature is active, keeping the binary smaller when not needed. See the README for usage details.

- **`XWWWFormUrlEncoded` Zero-Allocation Optimization:** Replaced internal `HashMap` with `Vec<(&[u8], &[u8])>` for form URL-encoded body parsing — eliminating heap allocations entirely on the hot request path.

---

## [4.0.8] - 2026-10-31

### 🚀 Added
- **`on_accept_connection` Feature Flag:** New opt-in feature (`--features on_accept_connection`) that lets you inspect or filter every incoming TCP connection immediately after `accept()`, before any HTTP parsing occurs. Exposes:
  - `PeerAction` enum — `Pass` to allow the connection, `Block` to drop it instantly.
  - `ServerTcpStream` type alias — resolves to `tokio::net::TcpStream` (or `tokio_uring::net::TcpStream` when `use_io_uring` is active).
  - `OnAcceptCallback` type — a plain `fn(&ServerTcpStream, &SocketAddr) -> PeerAction` callback.
  - `ServerConfigurations::set_on_accept_connection()` / `on_accept_connection()` — two ergonomic setter methods to register the callback.
- **New example:** `examples/on_accept_connection.rs` added to demonstrate the feature.

### ⚡ Improved
- **Smarter routing:** Multiple handlers with different HTTP methods can now be registered on the same path without conflicts — the router correctly resolves the right handler based on the request method every time.
- **More reliable dynamic paths:** Dynamic and static route registration now follows a unified, consistent flow, making routing behavior more predictable and less error-prone across all path configurations.


---

## [4.0.7]
- fix advancing the buffer size while handling massive data income 

## [4.0.6] - 2026-08-21
- updating macros and adding flexible functions to make the work more easier 
- Enhanced performance and added new features to improve HTTP request handling

## [4.0.4] - 2026-07-08
- adding support for advance headers interceptor

## [4.0.4] - 2026-07-08
- removed canceling the connection when there is unpredicted route
- much stable and widley tested version
- adding a lot of flexible methods like get_route for getting named routes
## [4.0.3] - 2026-06-25

- Updated file-sending macros to the optimized versions.
- Exported the `smallbox` crate dependency so users won't encounter local missing crate errors.
- Added recursive swallowing support for dynamic paths (e.g., catching trailing slashes/wildcards).

## [4.0.1] - 2026-06-13

### 🚀 Added
- **`fast_build!` Engine Feature:** Introduced a unified macro abstraction layer that automates server boilerplate, root initialization, and controller configurations. Features seamless signature flexibility supporting raw properties, multi-threaded state sharing (`thread_shared_struct`), nested controller trees (`children`), and interceptor middleware blocks.
- **Zero-Overhead `mini` Module:** Added bare-metal server building support meticulously optimized for tiny edge applications. Operates with strictly zero heap allocations and zero routing overhead via stack-allocated const generics and raw socket ring-buffer interaction through `CtxPtr`.
- **`LazyResponse` Pipeline Integration:** Added a high-performance deferred response layer (`LazyResponse`) to delay data assembly until the final microsecond of the connection cycle, maximizing throughput efficiency.
- **Advanced Interceptor Hierarchy:** Introduced parent interceptor cascading blocks (`apply_parents_interceptors`). Response interceptors are fully compatible and natively synchronized with the new `LazyResponse` architecture.

### ⚡ Optimized & Upgraded
- **`water_buffer` Core Overhaul:** Re-engineered internal buffers to scale raw throughput aggressively. Optimized single-byte iteration loops and per-connection allocation reuse to guarantee ultra-high performance and a stable workload baseline across major OS environments.
- **Parsing Velocity:** Enhanced internal memory layouts to keep HTTP/1 payload parsing speeds sustained down to a raw **1 microsecond runtime baseline**.

## 3.1.1 - 3.1.0
- Major performance optimizations and internal updates to ensure extremely high efficiency and speed, targeting top-tier benchmark results and aligning with the highest industry standards.
## 3.0.6
- splitting tls support to make the crate much easier to run in different environments so when you need to configure your server with tls you could add feature [support_tls]()
## 3.0.4
- fixes content length reading and increasing the size of parsing bytes to valid rust data type
- update packages 
## 3.0.2 
 - updates packages to the latest versions
## 3.0.1
 - breaking new records for speed and stability
 - adding more secure logics inside parsing http request and handling
 - new function implementations for controllers and capsules of the framework ( refers the way writing server application using water_http )
 - adding new facilities to writing responses using powerful rust macros
 - adding more styles for writing http requests and functions inside controllers
## 2.0.11
 - new send json method to context to make it much easier to use
 - new send status code method to send http status code as final response to the client inside context
 - multipart form data now support all arbitrary field headers 

## 2.0.10 
 - fixing linux kernel system call implementation in one of crates