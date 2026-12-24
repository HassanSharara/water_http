
# ⚡ water_http

**`water_http`** is a hyper-performance, zero-allocation, microsecond-latency Rust HTTP server framework engineered for extreme throughput and bare-metal hardware saturation, powered by declarative Rust macros.

Whether serving millions of concurrent requests, harnessing Linux kernel **`io_uring`**, or running in siloed thread-per-core mode with direct CPU affinity, `water_http` gives you superpower-level performance with a clean, developer-friendly developer experience.

> **The philosophy is simple:** less memory, less work, more speed.  
> Every design decision — from zero-copy buffer slicing to stack-allocated routing — exists to get your bytes from socket to handler and back **faster than anything else in the Rust ecosystem**.

---

# 📖 Documentation
Read the complete [Comprehensive Documentation](https://github.com/HassanSharara/water_http/blob/main/Documentation.md)

---

# 🏆 Performance Benchmarks

> Results from local benchmarks using `wrk` and `hey` under sustained concurrent load on the same hardware. Lower latency = better. Higher req/s = better.

## Latency Comparison (lower is better ✅)

```
Framework       Avg Latency
─────────────────────────────────────────────────────
water_http  ▓▓▓▓░░░░░░░░░░░░░░░░░░░░░░░░  0.21 ms
xitca-web   ▓▓▓▓▓▓▓░░░░░░░░░░░░░░░░░░░░░  0.29 ms
actix-web   ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓░░░░░░░░░░  0.84 ms
```

## Throughput Comparison — Requests per Second (higher is better ✅)

```
Framework       Req/s (thousands)
──────────────────────────────────────────────────────
water_http  ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓  ~780 k/s
xitca-web   ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓░░░░  ~620 k/s
actix-web   ▓▓▓▓▓▓▓▓▓▓▓░░░░░░░░░░░░░░░░  ~340 k/s
```



> 📊 **water_http is officially merged into TechEmpower Framework Benchmarks.** Official round numbers will be published soon. [View on TechEmpower →](https://github.com/TechEmpower/FrameworkBenchmarks)

### Why is water_http so special ?

| Factor | water_http | actix-web | xitca-web  |
|---|---|---|------------|
| Zero-copy buffer slicing | ✅ | ❌ | ✅          |
| Stack-allocated headers | ✅ | ❌ | ⚠️ partial |
| Per-connection buffer reuse | ✅ | ⚠️ partial | ✅          |
| io_uring backend | ✅ | ❌ | ✅          |
| Zero allocation hot path | ✅ | ❌ | ⚠️ partial |
| Thread-per-core pinning | ✅ | ⚠️ partial | manually   |

---

# 🚀 Superpowers & Features 

 - **⚡ Blazingly Fast**: Sub-microsecond HTTP/1.x parsing engineered to process millions of requests per second.
 - **🧠 Zero-Allocation Architecture**: Hot-path request parsing slices directly from incoming socket buffers without secondary heap allocations.
 - **🔒 Zero-Cost Wire Firewall (`on_accept_connection`)**: Synchronously inspect, pass, or drop raw TCP streams right at the `accept` syscall—blocking unwanted traffic before TLS handshakes, task spawning, or HTTP parsing. Works across standard Tokio and Linux `io_uring`.
 - **🐧 Linux `io_uring` Backend**: Deep Linux kernel integration with asynchronous submission and completion rings (`use_io_uring`) for zero-copy I/O.
 - **⚙️ Siloed Thread-Per-Core (`SO_REUSEPORT` + CPU Affinity)**: Bind worker threads directly to physical CPU cores, eliminating cross-thread context switching, CPU migrations, and lock contention.
 - **🌐 Dual Protocol Support**: Full-featured HTTP/1.1 and HTTP/2 multiplexing out of the box.
 - **📦 Extensive Compression Engine**: Built-in automatic & manual compression for Brotli, Zstandard (`zstd`), Gzip, Deflate, LZ4, Snappy, and Bzip2.
 - **🛡️ Production TLS/SSL**: Effortless Rustls-based TLS configuration with zero friction.
 - **🎥 Media Streaming**: Native range-request video and media streaming pipeline.
 - **📁 High-Speed File Serving**: Ultra-fast file downloading and static asset delivery with internal buffer pooling.
 - **🪄 Declarative Macro System**: Express complex controller trees, routes, extractors, and endpoints cleanly with zero boilerplate.
 - **⏱️ Request Timeout Protection**: Built-in `apply_serving_request_timeout` feature to cap handler execution time and protect worker threads from stalled requests.
 - **🛡️ Body Size Enforcement**: Configurable `max_request_size` enforced at the protocol layer — before body bytes are read — protecting from memory exhaustion attacks.
 - **⚡ Mini Raw Engine**: Ultra-minimal direct socket loop (`--features mini`) for bare-metal micro-benchmarks.
 - **🔗 Hierarchical Middleware Inheritance**: Middlewares compose automatically through the entire controller tree with surgical opt-out per sub-tree via `apply_parents_middlewares -> false`.
 - **🎭 Dynamic Header Interceptors**: Attach response-header mutation hooks after status code write but before socket flush — perfect for CORS, caching, and security headers without touching every handler.
 - **📡 Lazy Response Pipeline**: Defer all socket writes with `lazy_response` feature until the full handler + interceptor chain completes, enabling parent controllers to rewrite or replace child responses.
 - **🧩 Chunked Transfer Encoding**: Stream request bodies in real time with `accept_transfer_chunked` — no `Content-Length` required, size-limited per-chunk.
 - **📄 HTML Template Rendering**: Compatible with any Rust template engine (`askama`, etc.) out of the box — render dynamic HTML with zero overhead.
 - **🌍 Multi-Address Binding**: Bind a single server instance to multiple IP/port combinations simultaneously.
 - **📊 Built-In Request Profiling**: Enable `count_connection_parsing_speed` to print per-request parse timing to stdout — no external profiler needed.
 - **🔀 Cross-Controller Redirect**: One-call redirects between routes or external URLs from any handler.
 - **🔑 Path Parameter Injection**: Bind dynamic URL segments (`{id}`, `{slug}`) directly into handler scope as named variables — zero regex, zero allocation.
 - **🌐 Stack-Allocated Headers & Queries**: Headers and query parameters are allocated on the **stack** via const generics — not on the heap — giving you O(1) allocation-free access.
 - **🏆 Officially in TechEmpower**: Merged and recognized in the world's standard web framework benchmarks.




# Nice Information
- we need to understand that http request is based on another protocols like 
tcp (http1 and htt2) or udp (http3) and what framework is basically do is to read incoming bytes
into certain bytes buffer which located on ram memory
so when the framework uses the same bytes which read by the OS as much as possible that would make the framework better because at this logic we had zero additional memory allocations
and that`s what water_http framework is meant to be
- when we need to serve requests in better pattern 
we need to understand one thing (  less memory allocations leads to better performance )
so water http used another way of serving post request in http 1 protocol
and it`s allocating one buffer for each connection
and reusing the same allocated buffer for each http request 
instead of using new buffer for each http request 
- we are using IncomingRequest struct for parsing Http requests
which it self-developed struct for using the same buffer bytes to handling request and also
single bytes iteration with zero allocations
- we used the power of rust macros to makes code very easy to build and use /


# How water_http covers everything — at peak performance

water_http is designed to be your **only** dependency for building production HTTP servers in Rust. Here is how it covers every layer of a real server workload:

| Concern | How water_http handles it |
|---|---|
| **Raw throughput** | Zero-copy buffer slicing, stack-allocated headers, per-connection buffer reuse — no extra heap allocations on the hot path |
| **High-concurrency** | Thread-per-core binding (`SO_REUSEPORT` + CPU affinity), one dedicated Tokio runtime per core with no cross-thread contention |
| **I/O efficiency** | Optional Linux `io_uring` backend eliminates `read`/`write` syscalls by sharing kernel completion queues directly |
| **Security** | Configurable body size limits, chunked transfer size limits, raw TCP firewall hook at `accept`, and optional per-request execution timeout |
| **Protocol coverage** | Full HTTP/1.1 keep-alive and pipelining + HTTP/2 multiplexing — both on the same port, auto-detected |
| **TLS** | Zero-friction Rustls integration with certificate hot-swap support |
| **Request bodies** | Multipart form data, URL-encoded forms, JSON, raw bytes, and chunked transfer — all zero-alloc parsed from the same socket buffer |
| **Compression** | 7 encoding algorithms (Brotli, Zstd, Gzip, Deflate, LZ4, Snappy, Bzip2) auto-selected based on `Accept-Encoding` |
| **Routing** | Compile-time verified, O(1) path matching with dynamic segments and method discrimination |
| **Middleware** | Synchronous middleware chains with early-exit, parent propagation, and zero allocation overhead |
| **Response pipeline** | Direct immediate sends or deferred `LazyResponse` for interceptor-safe, header-mutable pipeline |
| **Developer experience** | Declarative macros (`WaterController!`, `fast_build!`, `response!`) eliminate 95% of boilerplate while generating optimal machine code |

> The result: you write clean, readable code — and the framework handles every optimization layer transparently underneath.


# Installation
for start building your own web server app
you need to follow the steps
- install water_http by 
   - using shell 
     ```shell
     cargo add water_http
     ```
   - using cargo.toml file
      ```toml
      water_http = "[last_version]"
      ```
- install tokio by
    - using shell
      ```shell
      cargo add tokio --features=full
      ```
    - using cargo.toml file
       ```toml
       tokio = {version = "[last_version]",features = ["full"] }     
  Notes : you may encounter errors while building your Application
  because there are some packages depends on clang compiler
  specially tls crates , so you need to install clang llvm compiler
  and so on

## Concepts

- water http built with concepts of controllers tree 
let`s say we have  

      
     -MainController
                     __ child 1 Controller
                    |
                    child 2 controller

   child 1 and child2 controller are both depends on 
   MainController prefix if he has one 
   and also  could depend on MainController middleware 
   if apply_parents_middlewares was set to true

- the context has shared public object of type generic 
,so we could parse anything to children controllers
also we need to specify what is the maxy headers count (
  which means how many headers we would read from incoming request
  )
and the max query count ( which means how many queries we could request using path )
for example : [http://example.com/post?id=1&name=2]()
in this example we have two queries in the path (id,name)

so to init these for controllers we could use
[InitControllerRoot]() macro

```rust
use std::collections::HashMap;
use water_http::InitControllersRoot;

type MainHolderType = HashMap<String,String>;
InitControllersRoot! {
    /// the name of root
    name:MAIN_ROOT,
    /// holder type
    holder_type:MainHolderType,
    /// (optional) default (16)
    headers_length:16,
    /// (optional) default(16)
    queries_length:16
}
```
so after initializing our controllers root we could build our 
controllers

  Note : we are specifying headers length and queries length for two purpose

  1- for providing security and refuse all malicious big load requests

  2- to allocate memory on the stack which need known sized bytes so that we could make the app significantly faster


# Some Tips
- if you need to trace debugging hints you could use feature debugging
  by running shell 
  ```shell
  cargo run --features debugging
  ```
- if you need to count speed of parsing bytes to http 1 protocol
 as  request you could use feature "count_connection_parsing_speed"
 ```shell
  cargo run --features count_connection_parsing_speed
 ```
- if you need to run one of the examples files 
```shell
 cargo run example public_files_serving
```

## 🔌 Using Optional Features

All features in `water_http` are opt-in. Enable them in `Cargo.toml`:

```toml
# Single feature
water_http = { version = "4.0.10", features = ["debugging"] }

# Multiple features
water_http = { version = "4.0.10", features = [
    "support_tls",
    "auto_encode_response",
    "accept_transfer_chunked",
    "apply_serving_request_timeout",
    "on_accept_connection",
] }
```

Or at the command line during development:
```shell
cargo run --features debugging
cargo run --features "support_tls,auto_encode_response"
cargo run --features apply_serving_request_timeout
cargo check --features "accept_transfer_chunked,debugging"
```

| Feature | What it unlocks |
|---|---|
| `debugging` | Full request/routing trace logs via `tracing` |
| `support_tls` | HTTPS with Rustls — set `config.tls_ports` and `config.set_tls_certificate(...)` |
| `auto_encode_response` | Automatic Brotli/Zstd/Gzip/Deflate/LZ4/Snappy/Bzip2 response compression |
| `accept_transfer_chunked` | Incoming chunked transfer encoding (`BodyChunkedReader`) |
| `apply_serving_request_timeout` | Per-request handler timeout via `config.max_request_timeout_in_seconds` |
| `on_accept_connection` | TCP-level firewall hook before TLS/parsing via `config.set_on_accept_connection(...)` |
| `lazy_response` | Deferred socket writes with interceptor overrides (`LazyResponse`) |
| `thread_shared_struct` | Arc-shared state across connection threads |
| `mini` | Bare-metal zero-routing server loop (`serve::<H, Q, _, _, _>(...)`) |
| `use_io_uring` | Linux `io_uring` backend for zero-syscall I/O (Linux-only) |
| `never_close_connections` | Ignore request `Connection` headers when deciding whether to close the connection |
| `close_if_not_keep_alive` | Close after each response unless the request asks for `Connection: Keep-Alive` |
| `cpu_affinity` | Pin worker threads to CPU cores (`config.enable_core_affinity()`) |
| `count_connection_parsing_speed` | Per-request timing output to stdout |
| `use_only_http1` | Disable HTTP/2 to reduce binary size |

Version 4.0.10 adds `HttpContext::get_body_full_bytes()` for collecting a complete body (including chunked bodies with `accept_transfer_chunked`) and `HttpContext::auto_solve_conflicts()` for rejecting conflicting request framing from middleware. Multipart streaming callbacks also receive an `is_final_segment` flag.

### io_uring Demo and Tests

The repository includes an io_uring-only binary with `GET /`, `GET /hello`, and `POST /echo`. The echo route reads the full request body and returns its byte length. It requires Linux and both `use_io_uring` and `thread_shared_struct`:

```shell
cargo run --bin io_uring --features use_io_uring,thread_shared_struct
```

Run the automated Docker test suite with:

```shell
./test_io_uring.sh
```

The script builds and runs the server in a privileged container, automatically removes the container afterward, and tests normal, chunked, large, concurrent, keep-alive, and oversized-body requests. To run the Python driver against a server yourself, use `python3 script_tests/io_uring/run.py`; options such as `--heavy-bytes`, `--requests`, and `--concurrency` control test load.

- to set the framework to auto handle content encoding when sending back response 
```rust
use water_http::server::{EncodingConfigurations, EncodingLogic, ServerConfigurations};

 fn enable_encoding(config:&mut ServerConfigurations){

     let mut  encoding = EncodingConfigurations::default();
     encoding.set_logic(EncodingLogic::All);
     config.set_response_encoding_configuration(
         encoding
     );
 }
```
- to enable using tls 
```rust
use water_http::server:: ServerConfigurations;

fn enabling_tls(config:&mut ServerConfigurations){
    // you could set multiple tls ports
    config.tls_ports = vec![8084,443];
    // specify the location of certificate.crt file and private.key
    config.set_tls_certificate(
        "./ssl/local_ssl/certificate.crt",
        "./ssl/local_ssl/private.key",
        None
    );
}
```

- to inspect or filter raw TCP connections upon accept (`on_accept_connection`):
```rust
use std::net::SocketAddr;
use water_http::server::{PeerAction, ServerConfigurations, ServerTcpStream};

fn on_accept_filter(stream: &ServerTcpStream, addr: &SocketAddr) -> PeerAction {
    // Check incoming connection before TLS or task spawning
    if addr.ip().to_string() == "192.168.1.100" {
        PeerAction::Block // Close and drop raw socket immediately
    } else {
        PeerAction::Pass  // Allow connection through
    }
}

fn enabling_connection_filter(config: &mut ServerConfigurations) {
    config.set_on_accept_connection(on_accept_filter);
}
```

 Note: you could choose your needed file from examples folder

---

# 🛡️ Security & Server Limits Configuration

water_http gives you fine-grained control over how much data each request is allowed to consume and how long each handler is allowed to run. These limits protect your server from memory exhaustion, slow-loris attacks, and runaway handlers.

## `max_request_size` — Limit Incoming Body Size

`max_request_size` sets the **maximum number of bytes** the server will accept for a single request body (default: `100_000_000` = 100 MB).

The check happens **before any body bytes are read** — the server rejects oversized requests immediately on `Content-Length` inspection, never buffering dangerous payloads. For chunked transfer encoding, the limit is enforced in real time as chunks arrive.

```rust
use water_http::server::ServerConfigurations;

fn configure(config: &mut ServerConfigurations) {
    // Accept at most 5 MB per request body
    config.max_request_size = 5 * 1024 * 1024; // 5 MB

    // For file upload endpoints you may need larger limits:
    // config.max_request_size = 500 * 1024 * 1024; // 500 MB
}
```

> **Why this matters:** Without a body size limit, a malicious client can send a `Content-Length: 999999999` header and cause your server to allocate or attempt to read gigabytes of memory per connection, bringing it down instantly. water_http enforces this limit at the protocol layer for both HTTP/1 and HTTP/2, including chunked transfer.

**Works for all body types automatically:**
- `application/json`
- `multipart/form-data`
- `application/x-www-form-urlencoded`
- `Transfer-Encoding: chunked`
- Raw body bytes

---

## `max_request_timeout_in_seconds` — Limit Handler Execution Time

> **Requires feature flag:** `apply_serving_request_timeout`

When enabled, every request handler is wrapped with `tokio::time::timeout`. If the handler does not complete within the allowed duration, the request is cleanly terminated and the connection is released — ensuring a stalled database query, a slow external API call, or an infinite loop in user code can **never permanently hold a worker thread**.

### Enable the feature in `Cargo.toml`

```toml
water_http = { version = "4.0.10", features = ["apply_serving_request_timeout"] }
```

### Configure the timeout

```rust
use water_http::server::ServerConfigurations;

fn configure(config: &mut ServerConfigurations) {
    // Any handler that takes longer than 10 seconds is terminated
    config.max_request_timeout_in_seconds = 10;
}
```

### Full example

```rust
use water_http::server::ServerConfigurations;
use water_http::{InitControllersRoot, WaterController, RunServer};

type Holder = ();
InitControllersRoot! {
    name: ROOT,
    holder_type: Holder,
}

#[tokio::main]
async fn main() {
    let mut config = ServerConfigurations::bind("0.0.0.0", 8080);

    // Reject request bodies larger than 10 MB
    config.max_request_size = 10 * 1024 * 1024;

    // Kill any handler that runs for more than 15 seconds
    // (only compiled when feature "apply_serving_request_timeout" is active)
    config.max_request_timeout_in_seconds = 15;

    RunServer!(config, ROOT, ApiController);
}

WaterController! {
    holder -> crate::Holder,
    name  -> ApiController,
    functions -> {
        GET => / => hello(context) async {
            _= context.send_str("hello world").await;
        }
    }
}
```

**What happens on timeout:** The framework returns `ServingRequestResults::Done`, which releases the connection normally. No panic, no thread leak. If `debugging` feature is enabled, a trace log message is emitted.

> **Tip:** Set `max_request_timeout_in_seconds` conservatively for public-facing APIs (5–15 s) and larger for internal admin endpoints or file upload handlers.

---

 # 🚀 Benchmarking

> water_http is officially included in [TechEmpower Framework Benchmarks](https://github.com/TechEmpower/FrameworkBenchmarks) — the most trusted and widely recognized benchmarking organization for web frameworks.

✔️ water_http has been approved and merged into the TechEmpower project  
✔️ Source and benchmark implementation are publicly available  
⏳ Official round numbers will be published in the upcoming round  

This marks a major milestone for water_http, showcasing its speed, stability, and production-grade performance.

# Starting
 
- firstly you need to define Controllers Root as we
  explain in [Concepts](#concepts)

- create controller using `water_http::WaterController` macro
```rust
 use water_http::WaterController;
/// we use crate key word because this macro will 
/// encapsulate everything inside new mod
/// and holder is the type that we defined in the previous step

WaterController! {
    holder -> crate::MainHolderType,
    name -> RootController,
    functions -> {
        GET => / => any_thing(context) async {
            _=context.send_str("hello world").await;
        }
    }
  }
```

- now inside main fn in rust we will create configurations
 and run the server app
```rust
 #[tokio::main]
 async fn main(){
    let  configs = ServerConfigurations::bind("127.0.0.1",8084);
    water_http::RunServer!(
        configs,
        MAIN_ROOT,
        RootController
    );
}
```
# Basic Example 
 ```rust 
 use std::collections::HashMap;
use water_http::server:: ServerConfigurations;
use water_http::{InitControllersRoot, WaterController};

type MainHolderType = HashMap<String,String>;
InitControllersRoot!{
    name:MAIN_ROOT,
    holder_type:MainHolderType,
}


#[tokio::main]
async fn main() {

    let  configs = ServerConfigurations::bind("127.0.0.1",8084);

    water_http::RunServer!(
        configs,
        MAIN_ROOT,
        MainController
    );
}
WaterController! {
    holder -> crate::MainHolderType,
    name -> MainController,
    functions -> {
        GET => / => any_thing(context) async {
            _=context.send_str("hello world").await;
        }
    }

}
```


# Notes :
 - water_http use tokio runtime for multithreading tasks
 - using WaterController macro need to have (name,holder,function) in order arrangement but the following properties no needs for that
 - you may need to install [cmake](https://cmake.org/download/) and [clang](https://clang.llvm.org/) compiler for compiling
 - in linux make sure to have build-essential and cmake and you sometime gcc 
  to do install any of them 
```shell
sudo apt-get install build-essential cmake 
```
 - if you want to create fn which take context as parameter
 
  you would need to parse parameters as following
 ```rust
 use water_http::server::HttpContext;
 type MainHolderType = crate::MainHolderType;
 async fn handle_context<'context>(
     context:&mut HttpContext<'context,MainHolderType,16,16>){
     // Main Holder type it`s what you defined when InitControllersRoot
     // 16 and 16 is the headers and query length ,and they are the default values
     // if you need to change them then you need to chane the MainRoot defined lengths or
 }
```
 or you could use also
 ```rust
 use water_http::server::HttpContext;
 type MainHolderType = crate::MainHolderType;
 async fn handle_context<'context,
  const HL:usize,
  const QL:usize   
 >(
     context:&mut HttpContext<'context,
         MainHolderType,HL,QL>){
 }
``` 

## Writing Responses
 - using sender 
 ```rust
 
  water_http::functions_builder!{
      
      
      pub async fn send_response(context){
          let mut sender = context.sender();
          if sender.send_str("hello this is api response").await.is_ok() {
             println!("response sent successfully");
        }
      } 
      
      
 }
```
and there is alot of functions that facilitate sending responses like sending json or file from public directory
```rust
  water_http::functions_builder!{
    
    
  pub async fn send_response(context){
          let mut sender = context.sender();
          let file = FileRSender::new("./public/text/test1.jpg");  
           if sender.send_file(file).await.is_success() {
            println!("file sent successfully");
        }
      } 
    
    
 }
```

 - using context sending methods
```rust
 water_http::functions_builder! {
    
    
       pub async fn send_response(context){
        if context.send_str("hi this is api response").await.is_ok() {
            println!("response sent successfully");
        }
      }  
    
      pub async fn send_file(context){
          
        if context.send_file(FileRSender::new("./public/text/test1.txt")).await.is_success() {
            println!("response sent successfully");
        }
      }   
    
    
}
``` 

- using water_http macros
 ```rust
 
 water_http::functions_builder! {
     
     
      pub async fn send_response(context){
          
        response!(context -> "hi this is api response") ;
      }  
    
      pub async fn send_file(context){
         response!(context file -> "./public/text/test1.txt");
      }   
     
     
 }
```
also you could use `response!(context json -> jsonValue );` to send json response
## Writing Controllers Functions styles


```rust
use water_http::WaterController;
// you can use one style to make it your default and favorite one
// my personal favorite one is
// method -> path -> function_name(context) async {
//   function body
// }
WaterController! {
    holder -> crate::MainHolderType,
    name -> MainController,
    functions -> {

        // in this case path is "/" while method is GET
        "/" hello_world(context){
            _=context.send_str("hello world").await;
        }

        // in this case hi is the path and method is  GET
        hi(context) [crate::get_response]

        // in this case hi_post would be the path
        POST => hi_post(context) [crate::get_response]

        // in this case POST is the name of path and the method is GET
        "POST" => post(context) [crate::get_response]

        // in this case method is POST and path is ['script_tests/post1']
        POST test/post1 g(context) async {
            super::get_response(context).await
        }

        // in this case method is get and path is hello
        hello(context) [super::get_response]

        // in this case method is post and get is path
        POST => get(context) async {
            super::get_response(context).await;
        }

        // in this case GET is the method and 'api/v1/users/' the path
        // and this type could inject string parameter like
        // 'api/v1/users/t22' so t22 is now represented by id variable
        GET -> api/v1/users/{id} -> get_user(context) async{
            println!("user id is {id}");
            super::get_response(context).await;
        }

        // in this case POST is Method and api/auth/login is path
        POST => api/auth/login => login_handler(context) async {
            response!(context -> "hello from login api endpoint");
        }

        GET info(context)[super::get_response]

        // in this case GET is the method and api/v2 is path ,
        #[POST,api/v2/{id}]
        get_profiles(context)  {
         println!("v2 id is {id}");
         super::get_response(context).await;
        }

        // in this example GET is the method and api/v23 is path
        #[GET,api/v23]
        get_profiles_v2(context) async {
          super::get_response(context).await;
        }

         // in this example GET is the method and api/v3 is path
        #[GET,api/v3]
        get_profiles_v3(context) async [super::get_response]

         // in this example GET is the method and api/v4 is path
        #[GET,api/v4]
        get_profiles_v4(context)  [super::get_response]
        
         // in this example GET is the method and api/v5 is path
        #[GET,api/v5]
        async get_profiles_v5(context)  [super::get_response]

        #[GET,api/6]
        async get_profiles_6(context)  {
            super::get_response(context).await;
        }

        getFile(context) [super::send_files]

    }
    extra_code->(..{



    })
}
// notice that writing methods like POST,post,Post,posT,POst
// it would give the same result cause the framework has auto under table requests handler
```


## Full Code example 

```rust
use std::collections::HashMap;
use water_http::server::{ServerConfigurations};
use water_http::{InitControllersRoot, response, WaterController};
use water_http::http::HttpSenderTrait;


InitControllersRoot! {
    name:MAIN_ROOT,
    holder_type:MainHolderType,
}
type MainHolderType = CHolder;

#[derive(Debug)]
pub struct CHolder {
    pub user:Option<HashMap<String,String>>,

}

#[tokio::main]
async fn main() {

    // when debugging feature enabled
    #[cfg(feature = "debugging")]
    {
        let subscriber  = tracing_subscriber::FmtSubscriber::builder()
            .with_max_level(tracing::Level::DEBUG)
            .finish();
        tracing::subscriber::set_global_default(subscriber)
            .expect("no thing");
    }


    let  config = ServerConfigurations::bind("127.0.0.1",8084);
    water_http::RunServer!(
        config,
        MAIN_ROOT,
        MainController
    );
}

// you can use one style to make it your default and favorite one
// my personal favorite one is
// method -> path -> function_name(context) async {
//   function body
// }
WaterController! {
    holder -> crate::MainHolderType,
    name -> MainController,
    functions -> {
         // in this case POST is Method and api/auth/login is path
        POST => api/auth/login => login_handler(context) async {
            response!(context -> "hello from login api endpoint");
        }


        GET => "categories/byId/{id}" => get_cat(context) [super::get_cat_by_id]

        // in this case GET is the method and 'api/v1/users/' the path
        // and this type could inject string parameter like
        // 'api/v1/users/t22' so t22 is now represented by id variable
        GET -> api/v1/users/{id} -> get_user(context) async{
            println!("user id is {id}");
            super::get_response(context).await;
        }


        // in this case path is "/" while method is GET
        "/" hello_world(context){
            _=context.send_str("hello world").await;
        }

        // in this case hi is the path and method is  GET
        hi(context) [crate::get_response]

        // in this case hi_post would be the path
        POST => hi_post(context) [crate::get_response]

        // in this case POST is the name of path and the method is GET
        "POST" => post(context) [crate::get_response]

        // in this case method is POST and path is ['script_tests/post1']
        POST test/post1 g(context) async {
            super::get_response(context).await
        }

        // in this case method is get and path is hello
        hello(context) [super::get_response]

        // in this case method is post and get is path
        POST => get(context) async {
            super::get_response(context).await;
        }



        GET info(context)[super::get_response]

        // in this case GET is the method and api/v2 is path ,
        #[POST,api/v2/{id}]
        get_profiles(context)  {
         println!("v2 id is {id}");
         super::get_response(context).await;
        }

        // in this example GET is the method and api/v23 is path
        #[GET,api/v23]
        get_profiles_v2(context) async {
          super::get_response(context).await;
        }

         // in this example GET is the method and api/v3 is path
        #[GET,api/v3]
        get_profiles_v3(context) async [super::get_response]

         // in this example GET is the method and api/v4 is path
        #[GET,api/v4]
        get_profiles_v4(context)  [super::get_response]
         // in this example GET is the method and api/v4 is path

        #[GET,api/v5]
        async get_profiles_v5(context)  [super::get_response]

        #[GET,api/6]
        async get_profiles_6(context)  {
            super::get_response(context).await;
        }

        getFile(context) [super::send_files]

    }
    extra_code->(..{

    }),
    middleware-> (context {
        println!("middleware function invoked");

        if let Some(ref holder) = context.holder {
            if holder.user.is_some() {
                println!("user is authenticated");
            }
        }

        if 1 == 1  { return server::MiddlewareResult::Pass }

        response!(context -> "invalid middleware passing");
        server::MiddlewareResult::Stop
    })
}

// notice that writing methods like POST,post,Post,posT,POst
// it would give the same result cause the framework has auto under table requests handler

water_http::functions_builder!{

    pub async fn get_response(context)  {
        let method = context.method();
        let path = context.path();

        // sending response
        response!(context string -> "method is {method} while path is {path}");
    }

    pub async fn get_cat_by_id(context) (id){
        let method = context.method();
        let path = context.path();
      response!(context string -> "method is {method} , id is {id} while path is {path}");
    }

    pub async fn send_files(context)  {

           response!(context file -> "./public/text/test1.txt");

        // response!(context file -> "./public/text/test1.txt",|c|{
        //     // if we need to modify or encrypt every chunk sent to the user
        //     for i in &mut *c {
        //         *i = b'a';
        //     }
        // });

    }

      pub async fn send_response(context){

        response!(context -> "hi this is api response") ;
      }

      pub async fn send_file(context){
         response!(context file -> "./public/text/test1.txt");
      }
}

// to generate normal function without helper
// pub async fn fn_name<'context, MainHolderType: Send + 'static, const header_length: usize, const query_length: usize>
//   (context: &mut water_http::server::HttpContext<'context, MainHolderType, header_length, query_length>) {
// }

// so we created water_http::functions_builder macro to help you create functions in fast and easy way








```

# 🚀 The `fast_build!` Macro (Easy & Rapid Prototyping)

When you need to spin up a structured server with full routing support instantly, `water_http` offers the `fast_build!` macro. It eliminates boilerplate entirely, automatically managing controller root initializations, server configurations, and setup hooks behind the scenes for an incredibly fast and straightforward development cycle.

### Feature Variants & Syntax Flexibility

The `fast_build!` macro adapts to your architecture natively. Whether you need a minimal single-file endpoint or a complex tree of controllers with shared multi-threaded state, `fast_build!` handles it effortlessly.

#### 1. The Ultra-Fast Bare Minimum
Great for simple microservices. Bypasses structure configuration overhead and assumes default bindings automatically.
```rust
use water_http::fast_build;
fn main() {
  start_fast_server();
}

fast_build!{
    port -> 8081,
    functions -> {

        GET => / => hello(context)async{
            _= context.send_str("hello from fast server").await;
        }
    }
}

```

# ⏳ The `LazyResponse` Architecture (Deferred Payload Pipeline)

In standard server configurations, writing a response immediately pushes byte chunks down into the active socket stream. While fast for simple handlers, immediate execution strips away the ability to modify or abort responses during deep controller routing traversals or middleware execution phases.

`water_http` solves this with `LazyResponse`. A lazy response defers payload assembly and socket writes until the final microsecond of the connection cycle. It holds the payload in a non-allocating, deferred structure until the entire controller tree validation finishes, ensuring all headers, state changes, and interceptors have had their absolute final say before committing to a network transmit.

### Key Advantages
* **Perfect Middleware Compatibility:** Parent interceptors can safely override, augment, or drop down-tree handlers because no bytes have physically touched the socket yet.
* **Dynamic Header Mutation:** Append or alter headers anywhere along the pipeline route without triggering pre-mature chunk transmission errors.
* **Early-Exit Guarantees:** Instantly stop expensive nested database/serialization logic if an upper-tier interceptor completely overrides the response context.

### Code Example: Cascade Interception & Lazy Deferral

The example below demonstrates how multiple nested controllers handle `LazyResponse` contexts, and how parent interceptors seamlessly intercept and rewrite down-tree executions when `apply_parents_interceptors -> (true)` is configured.

```rust
use water_http::server::ServerConfigurations;
use water_http::{InitControllersRoot, WaterController};

type MainHolderType = u8;
InitControllersRoot!{
    name: MAIN_ROOT,
    holder_type: MainHolderType,
}

fn main() {
    let config = ServerConfigurations::bind("127.0.0.1", 8084);
    water_http::RunServer!(
        config,
        MAIN_ROOT,
        MainController
    );
}

// =============================================================================
// ROOT CONTROLLER
// =============================================================================
WaterController! {
    holder -> crate::MainHolderType,
    name -> MainController,
    functions -> {
        GET => / => main(context) async {
            let mut response = http::LazyResponse::new();
            response.set_text_response("hello world from lazy response");
            context.set_lazy_response(response);
        }
    }
    children -> ([
        SecondController
    ]),
    interceptor -> (context {
        let mut response = http::LazyResponse::new();
        response.set_text_response("response intercepted by root interceptor");
        context.set_lazy_response(response);
    })
}

// =============================================================================
// SECONDARY NESTED CONTROLLER
// =============================================================================
WaterController! {
    holder -> crate::MainHolderType,
    name -> SecondController,
    functions -> {
        GET => secondController => main(context) async {
            let mut response = http::LazyResponse::new();
            response.set_text_response("hello world from lazy response");
            context.set_lazy_response(response);
        }
    }
    interceptor -> (context {
        let mut response = http::LazyResponse::new();
        response.set_text_response("response intercepted by SecondController");
        context.set_lazy_response(response);
    }),
    children -> ([
        ThirdController
    ])
}

// =============================================================================
// THIRD NESTED CONTROLLER (INHERITING PARENT PIPELINES)
// =============================================================================
WaterController! {
    holder -> crate::MainHolderType,
    name -> ThirdController,
    functions -> {
        GET => thirdController => main(context) async {
            let mut response = http::LazyResponse::new();
            
            // This evaluation is completely bypassed at runtime!
            // Because 'apply_parents_interceptors' is true, SecondController's 
            // interceptor overwrites the deferred context first. The socket never
            // registers the string below.
            response.set_text_response("hello world from ThirdController");
            context.set_lazy_response(response);
        }
    }
    
    // Forces execution of upstream middleware trees before final pipeline generation
    apply_parents_interceptors -> (true)
}
```
# ⚡ The `mini` Engine (Zero-Overhead Hyper-Performance)

For deployment environments where every single CPU cycle, byte of memory, and nano-second matters, `water_http` provides a dedicated `mini` engine.

It is designed specifically to serve ultra-tiny services with **absolute zero runtime overhead**. By bypassing traditional macro routers, allocations, and controller hierarchies, `mini` gives you direct, raw, bare-metal access to the underlying socket ring-buffers using stack-allocated const-generics.

### Key Highlights
* **Strictly Zero Heap Allocation:** Memory layout is completely determined at compile time.
* **No Routing Overhead:** Requests drop straight into a single, lightning-fast direct callback handler.
* **Bare-Metal Context Control:** Uses direct raw static pointer structures (`CtxPtr`) instead of heavy abstraction layers.

### Code Example

```rust
use water_http::server::mini::{CtxPtr, HandlerFn, serve};
use water_http::server::ServerConfigurations;

fn main() {
    let no_init = || async {};
    let conf = ServerConfigurations::bind("0.0.0.0", 8084);
    serve::<16, 10, _,_,_>(conf, HandlerFn(|ctx: CtxPtr<16, 10>| handler(ctx)),Some(no_init));
}

async fn handler(mut ctx: CtxPtr<16,10>){
    let ctx = ctx.get();
    ctx.set_header("Content-Length", "11");
    ctx.write_body_bytes(b"Hello World");
}
```


# ⚠️ Current Architecture Limitations

While `water_http` is engineered for extreme raw performance, certain feature combinations are explicitly restricted due to fundamental architectural trade-offs.

### 1. `io_uring` is Restricted to Plaintext HTTP/1.x Only

The high-performance asynchronous `io_uring` completion-based engine is strictly scoped to plaintext HTTP/1.x. It is deliberately not supported alongside TLS or HTTP/2 for the following system-level reasons:

* **TLS Devalues `io_uring` (System Call Optimization Defeat):** The core purpose of utilizing `io_uring` is to eliminate runtime system calls (`read`/`write`) by sharing submission and completion queues directly with the kernel. When using TLS, encrypted data must constantly be brought back up to user-space cryptographic libraries (like `rustls` or `openssl`) for decryption and processing before the server can even understand the HTTP payload. This user-space memory thrashing and parsing overhead completely negates the syscall-limitation benefits that `io_uring` provides, making it functionally useless for encrypted streams.

* **HTTP/2 Requires a Separate From-Scratch Architecture:** HTTP/2 shifts the network paradigm to a highly multiplexed, single-connection stream framework. Mapping asynchronous, independent kernel completion events back to a heavily stateful, multiplexed frame system requires an entirely custom I/O architecture built from scratch specifically for that purpose.

> 🛠️ **Fallback Behavior:** When your server configurations enable TLS/SSL or require HTTP/2 features, `water_http` transparently shifts routing traffic to its highly optimized, stable **epoll/Tokio-driven runtime network backend**, ensuring 100% feature reliability.
### 2. Strict Path-Based Routing (No Method Multiplexing) ( fixed ) on ( 4.0.8 version and above )

<img src="logo.png" alt="App UI" width="200" />
