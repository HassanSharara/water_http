

pub (crate) mod connection;
pub(crate) mod configurations;
mod tls;
mod sr_context;

#[cfg(feature = "thread_shared_struct")]
use std::future::Future;
pub  use sr_context::*;

#[doc(hidden)]
pub mod errors;
mod capsule;
// #[cfg(feature = "auto_encode_response")]
pub mod encoding;
pub (crate) mod io;
#[cfg(not(feature = "use_io_uring"))]
pub mod mini;
mod macros;
// pub mod channels;
// pub(crate) mod io;

#[cfg(feature = "auto_encode_response")]
pub use encoding::*;

pub use capsule::*;

use std::io as stdio;
#[cfg(not(feature = "use_io_uring"))]
use std::net::SocketAddr;
#[cfg(not(feature = "use_io_uring"))]
use std::net::{ ToSocketAddrs};
// #[cfg(feature = "debugging")]
// use std::ops::Deref;

#[cfg(feature = "support_tls")]
use std::sync::Arc;
#[cfg(all(not(feature = "use_tokio_send"),not(feature = "use_io_uring")))]
use tokio::task::LocalSet;
#[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
use tokio_rustls::TlsAcceptor;
// #[cfg(feature = "debugging")]
// use tracing::{debug};
pub use configurations::*;
use crate::server::connection::{ConnectionStream, WaterStream};
use crate::server::matcher::{DynamicPathVec, Matcher, MatcherInitializer, PathHolder};

pub(crate) static mut STATIC_SERVER_CONFIGURATION:Option<ServerConfigurations> = None;

#[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send"), not(feature = "use_io_uring")))]
pub(crate) mod local_dist {
    use std::cell::Cell;
    use std::cell::RefCell;
    use std::net::{SocketAddr, TcpStream as StdTcpStream};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::OnceLock;
    use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

    pub(crate) type MigrateMsg = (StdTcpStream, SocketAddr);

    static WORKER_SENDERS: OnceLock<Vec<UnboundedSender<MigrateMsg>>> = OnceLock::new();
    static WORKER_HOT: OnceLock<Vec<AtomicUsize>> = OnceLock::new();
    static RR_CURSOR: AtomicUsize = AtomicUsize::new(0);

    thread_local! {
        static MY_WORKER_ID: Cell<Option<usize>> = const { Cell::new(None) };
        static MY_RX: RefCell<Option<UnboundedReceiver<MigrateMsg>>> = const { RefCell::new(None) };
    }

    pub(crate) fn init(worker_count: usize) -> Vec<UnboundedReceiver<MigrateMsg>> {
        let mut txs = Vec::with_capacity(worker_count);
        let mut rxs = Vec::with_capacity(worker_count);
        let mut hot = Vec::with_capacity(worker_count);
        for _ in 0..worker_count {
            let (tx, rx) = unbounded_channel();
            txs.push(tx);
            rxs.push(rx);
            hot.push(AtomicUsize::new(0));
        }
        let _ = WORKER_SENDERS.set(txs);
        let _ = WORKER_HOT.set(hot);
        rxs
    }

    pub(crate) fn set_worker_context(id: usize, rx: UnboundedReceiver<MigrateMsg>) {
        MY_WORKER_ID.with(|c| c.set(Some(id)));
        MY_RX.with(|r| *r.borrow_mut() = Some(rx));
    }

    pub(crate) fn take_receiver() -> Option<UnboundedReceiver<MigrateMsg>> {
        MY_RX.with(|r| r.borrow_mut().take())
    }

    #[inline(always)]
    pub(crate) fn worker_id() -> Option<usize> {
        MY_WORKER_ID.with(|c| c.get())
    }

    #[inline(always)]
    pub(crate) fn inc_hot(id: usize) {
        if let Some(hot) = WORKER_HOT.get() {
            if let Some(slot) = hot.get(id) {
                slot.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    #[inline(always)]
    pub(crate) fn dec_hot(id: usize) {
        if let Some(hot) = WORKER_HOT.get() {
            if let Some(slot) = hot.get(id) {
                slot.fetch_sub(1, Ordering::Relaxed);
            }
        }
    }

    #[inline(always)]
    pub(crate) fn hot_count(id: usize) -> usize {
        WORKER_HOT
            .get()
            .and_then(|hot| hot.get(id))
            .map_or(0, |s| s.load(Ordering::Relaxed))
    }

    /// Sends a plaintext `StdTcpStream` to a worker that currently has 0 hot connections.
    pub(crate) fn try_offload(my_id: usize, stream: StdTcpStream, peer: SocketAddr) -> Result<(), StdTcpStream> {
        let (Some(senders), Some(hot)) = (WORKER_SENDERS.get(), WORKER_HOT.get()) else {
            return Err(stream);
        };
        let n = senders.len();
        if n <= 1 {
            return Err(stream);
        }
        let start = RR_CURSOR.fetch_add(1, Ordering::Relaxed);
        for offset in 0..n {
            let target = (start + offset) % n;
            if target == my_id {
                continue;
            }
            if hot[target].load(Ordering::Relaxed) == 0 {
                return senders[target].send((stream, peer)).map_err(|e| e.0 .0);
            }
        }
        Err(stream)
    }
}
#[allow(static_mut_refs)]
pub (crate)  fn get_server_config()->&'static ServerConfigurations{
    unsafe  {
           STATIC_SERVER_CONFIGURATION.as_ref().unwrap()
    }
}


/// running given server configurations with Controller Root
pub  fn run_server<
    #[cfg(feature = "use_tokio_send")]
    Holder:Send + 'static + std::fmt::Debug,
    #[cfg(not(feature = "use_tokio_send"))]
    Holder,


    #[cfg(all(feature = "thread_shared_struct",not(feature = "use_tokio_send")))]
    SHARED:Clone,

    #[cfg(all(feature = "thread_shared_struct",feature = "use_tokio_send"))]
    SHARED:Clone + Send + 'static,
    const HS:usize,const QS:usize
    > (
    config:ServerConfigurations,
    #[cfg(feature = "thread_shared_struct")]
    controller:&'static mut CapsuleWaterController<Holder,SHARED,HS,QS>,




    #[cfg(not(feature = "thread_shared_struct"))]
    controller:&'static mut CapsuleWaterController<Holder,HS,QS>,

    #[cfg(all(feature = "use_tokio_send",feature = "thread_shared_struct"))]
    shared_factory:fn()->std::pin::Pin<Box<dyn Future<Output=SHARED>+Send>>,
    #[cfg(all(feature = "thread_shared_struct",not(feature = "use_tokio_send")))]
    shared_factory:fn()->std::pin::Pin<Box<dyn Future<Output=SHARED>>>,

    #[cfg(feature = "thread_shared_struct")]
    static_path:&'static mut Option<matcher::MatcherMap<String,Vec<PathHolder<Holder,SHARED,HS,QS>>>>,
    #[cfg(feature = "thread_shared_struct")]
    dynamic_path:&'static mut Option<matcher::MatcherMap<usize,DynamicPathVec<Holder,SHARED,HS,QS>>>,

    #[cfg(not(feature = "thread_shared_struct"))]
    static_path:&'static mut Option<matcher::MatcherMap<String,Vec<PathHolder<Holder,HS,QS>>>>,
    #[cfg(not(feature = "thread_shared_struct"))]
    dynamic_path:&'static mut Option<matcher::MatcherMap<usize,DynamicPathVec<Holder,HS,QS>>>,
)
{
    // {
    //     #[cfg(feature = "thread_shared_struct")]
    //     {
    //         channels::serve_connections_by_channels(
    //             config,
    //             controller,
    //             shared_factory,
    //             static_path,
    //             dynamic_path,
    //         );
    //     }
    //     #[cfg(not(feature = "thread_shared_struct"))]
    //     {
    //         channels::serve_connections_by_channels(
    //             config,
    //             controller,
    //             static_path,
    //             dynamic_path,
    //         );
    //     }
    //     return
    // }
    // 1. GLOBAL INITIALIZATION
    unsafe { STATIC_SERVER_CONFIGURATION = Some(config); }
    let conf = get_server_config();

    controller.set_up(String::new());
    controller.____insure_binding();

    // 2. MATCHER SERIALIZATION
    *static_path = Some(matcher::MatcherMap::default());
    *dynamic_path = Some(matcher::MatcherMap::default());
    let sp = static_path.as_mut().unwrap();
    let dp = dynamic_path.as_mut().unwrap();
    _ = MatcherInitializer::serialize(sp, dp, controller);

    // Cast the controller to a 'static reference safely for threads
    #[cfg(feature = "thread_shared_struct")]
        let controller_ptr: &'static CapsuleWaterController<Holder, SHARED, HS, QS> = unsafe { &*(controller as *const _) };
    #[cfg(not(feature = "thread_shared_struct"))]
        let controller_ptr: &'static CapsuleWaterController<Holder, HS, QS> = unsafe { &*(controller as *const _) };
    #[cfg(all(not(feature = "use_io_uring"),not(feature = "use_tokio_send")))]
    let listener_count = conf.listeners_count;
    // 3. MULTI-THREADED (TOKIO SEND) ARCHITECTURE

    // for (ip,port) in &conf.addresses {
    //     println!("Listening on ip = {} , port {}",ip,port);
    // }
    #[cfg(feature = "use_tokio_send")]
    {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(conf.worker_threads_count)
            .build()
            .unwrap();

        rt.block_on(async move {
            for address in &conf.addresses {
                let matcher = Matcher::new(static_path.as_ref().unwrap(), dynamic_path.as_ref().unwrap());
                let addr = address.clone();
                tokio::spawn(async move {
                    #[cfg(feature = "thread_shared_struct")]
                        let _ = run_server_with_address(&addr, controller_ptr, shared_factory, matcher).await;
                    #[cfg(not(feature = "thread_shared_struct"))]
                        let _ = run_server_with_address(&addr, controller_ptr, matcher).await;
                });
            }
            // Keep runtime alive
            std::future::pending::<()>().await;
        });
    }

    // 4. SILOED (LOCALSET / IO_URING) ARCHITECTURE
    #[cfg(not(feature = "use_tokio_send"))]
    {
        let mut os_threads = vec![];
        #[cfg(feature = "cpu_affinity")]
            let core_ids = if conf.core_affinity { core_affinity::get_core_ids() } else { None };

        #[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send"), not(feature = "use_io_uring")))]
        let mut migrate_rxs = local_dist::init(conf.worker_threads_count);

        // We spawn exactly worker_threads_count.
        // Each thread will bind to ALL addresses in the config via SO_REUSEPORT.
        for _i in 0..conf.worker_threads_count {
            let addresses = conf.addresses.clone();
            let matcher = Matcher::new(static_path.as_ref().unwrap(), dynamic_path.as_ref().unwrap());

            #[cfg(feature = "cpu_affinity")]
                let core_id = core_ids.as_ref().and_then(|ids| ids.get(_i % ids.len()).cloned());
            #[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send"), not(feature = "use_io_uring")))]
            let migrate_rx = migrate_rxs.remove(0);

            let thread = std::thread::spawn(move || {
                #[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send"), not(feature = "use_io_uring")))]
                local_dist::set_worker_context(_i, migrate_rx);
                // Set CPU Affinity
                #[cfg(feature = "cpu_affinity")]
                if let Some(id) = core_id {
                    core_affinity::set_for_current(id);
                }

                // A: IO_URING PATH
                #[cfg(feature = "use_io_uring")]
                {
                    tokio_uring::start(async move {
                        for addr in addresses {
                            let matcher = matcher.clone();
                            tokio_uring::spawn(async move {
                                #[cfg(feature = "thread_shared_struct")]
                                    let _ = run_server_with_address(&addr, controller_ptr, shared_factory, matcher).await;
                                #[cfg(not(feature = "thread_shared_struct"))]
                                    let _ = run_server_with_address(&addr, controller_ptr, matcher).await;
                            });
                        }
                        std::future::pending::<()>().await;
                    });
                }

                // B: TOKIO LOCAL SET PATH
                #[cfg(not(feature = "use_io_uring"))]
                {


                    #[cfg(tokio_unstable)]


                    {
                        let rt = tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build_local(Default::default())
                            .unwrap();
                        rt.block_on(async move {
                            for addr in addresses {
                                let matcher = matcher.clone();
                                for _ in 0..listener_count {
                                    let addr = addr.clone();
                                    let matcher = matcher.clone();
                                    tokio::task::spawn_local(async move {
                                        #[cfg(feature = "thread_shared_struct")]
                                            let _ = run_server_with_address(&addr, controller_ptr, shared_factory, matcher).await;
                                        #[cfg(not(feature = "thread_shared_struct"))]
                                            let _ = crate::server::run_server_with_address(&addr, controller_ptr, matcher).await;
                                    });
                                }

                            }
                            std::future::pending::<()>().await;
                        });
                    }

                    #[cfg(not(tokio_unstable))]
                    {
                        let rt = tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            // .max_blocking_threads(conf.worker_threads_count * 4)
                            .build()
                            .unwrap();
                        let local = LocalSet::new();

                        rt.block_on(local.run_until(async move {
                            for addr in addresses {
                                let matcher = matcher.clone();
                                for _ in 0..listener_count {
                                    let matcher = matcher.clone();
                                    let addr = addr.clone();
                                    tokio::task::spawn_local(async move {
                                        #[cfg(feature = "thread_shared_struct")]
                                            let _ = run_server_with_address(&addr, controller_ptr, shared_factory, matcher).await;
                                        #[cfg(not(feature = "thread_shared_struct"))]
                                            let _ = run_server_with_address(&addr, controller_ptr, matcher).await;
                                    });
                                }
                            }
                            std::future::pending::<()>().await;
                        }));
                    }


                }
            });
            os_threads.push(thread);
        }

        for thread in os_threads {
            let _ = thread.join();
        }
    }
}


#[cfg(feature = "use_io_uring")]
fn create_tokio_uring_listener(address: &str, port: &u16, backlog: u32) -> tokio_uring::net::TcpListener {
    use std::net::ToSocketAddrs;
    #[cfg(unix)]
    {
        use std::os::unix::io::FromRawFd;
        let addr_str = format!("{address}:{port}");
        let socket_addr = addr_str
            .to_socket_addrs()
            .unwrap()
            .next()
            .expect("Invalid address");
        let (domain, addr_ptr, addr_len) = match &socket_addr {
            std::net::SocketAddr::V4(v4) => {
                let raw = libc::sockaddr_in {
                    sin_family: libc::AF_INET as libc::sa_family_t,
                    sin_port: v4.port().to_be(),
                    sin_addr: libc::in_addr {
                        s_addr: u32::from_ne_bytes(v4.ip().octets()),
                    },
                    sin_zero: [0; 8],
                };
                (
                    libc::AF_INET,
                    Box::into_raw(Box::new(raw)) as *const libc::sockaddr,
                    std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
                )
            }
            std::net::SocketAddr::V6(v6) => {
                let raw = libc::sockaddr_in6 {
                    sin6_family: libc::AF_INET6 as libc::sa_family_t,
                    sin6_port: v6.port().to_be(),
                    sin6_flowinfo: v6.flowinfo(),
                    sin6_addr: libc::in6_addr {
                        s6_addr: v6.ip().octets(),
                    },
                    sin6_scope_id: v6.scope_id(),
                };
                (
                    libc::AF_INET6,
                    Box::into_raw(Box::new(raw)) as *const libc::sockaddr,
                    std::mem::size_of::<libc::sockaddr_in6>() as libc::socklen_t,
                )
            }
        };
        unsafe {
            let fd = libc::socket(
                domain,
                libc::SOCK_STREAM | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
                0,
            );
            assert!(fd >= 0, "Failed to create io_uring listener socket");
            let one: libc::c_int = 1;
            libc::setsockopt(
                fd,
                libc::SOL_SOCKET,
                libc::SO_REUSEADDR,
                (&one as *const libc::c_int).cast(),
                std::mem::size_of::<libc::c_int>() as libc::socklen_t,
            );
            libc::setsockopt(
                fd,
                libc::SOL_SOCKET,
                libc::SO_REUSEPORT,
                (&one as *const libc::c_int).cast(),
                std::mem::size_of::<libc::c_int>() as libc::socklen_t,
            );
            let bind_res = libc::bind(fd, addr_ptr, addr_len);
            if domain == libc::AF_INET {
                drop(Box::from_raw(addr_ptr as *mut libc::sockaddr_in));
            } else {
                drop(Box::from_raw(addr_ptr as *mut libc::sockaddr_in6));
            }
            assert!(bind_res == 0, "io_uring bind failed");
            let listen_res = libc::listen(fd, backlog as libc::c_int);
            assert!(listen_res == 0, "io_uring listen failed");
            let std_listener = std::net::TcpListener::from_raw_fd(fd);
            return tokio_uring::net::TcpListener::from_std(std_listener)
                .expect("cannot convert std listener to tokio-uring listener");
        }
    }
    #[cfg(not(unix))]
    {
        let _ = backlog;
        let ad = format!("{address}:{port}");
        tokio_uring::net::TcpListener::bind(ad.parse().unwrap()).unwrap()
    }
}

#[inline(always)]
async fn run_server_with_address<
    #[cfg(feature = "use_tokio_send")]
    Holder:Send + 'static + std::fmt::Debug,
    #[cfg(not(feature = "use_tokio_send"))]
    Holder,
    #[cfg(all(feature = "thread_shared_struct",not(feature = "use_tokio_send")))]
    SHARED:Clone,
    #[cfg(all(feature = "thread_shared_struct",feature = "use_tokio_send"))]
    SHARED:Clone + Send + 'static,
    const HS:usize,const QS:usize,>(
    (address,port):&(String,u16),
    #[cfg(feature = "thread_shared_struct")]
    controller:&'static  CapsuleWaterController<Holder,SHARED,HS,QS>,
    #[cfg(not(feature = "thread_shared_struct"))]
    controller:&'static  CapsuleWaterController<Holder,HS,QS>,
    #[cfg(all(feature = "use_tokio_send",feature = "thread_shared_struct"))]
    shared_factory:fn()->std::pin::Pin<Box<dyn Future<Output=SHARED>+Send>>,
    #[cfg(all(feature = "thread_shared_struct",not(feature = "use_tokio_send")))]
    shared_factory:fn()->std::pin::Pin<Box<dyn Future<Output=SHARED>>>,

    #[cfg(feature = "thread_shared_struct")]
    matcher:Matcher<Holder,SHARED,HS,QS>,
    #[cfg(not(feature = "thread_shared_struct"))]
    matcher:Matcher<Holder,HS,QS>
)->stdio::Result<()>
{

    let server_config = get_server_config();

    // 1. Listener Initialization
    #[cfg(feature = "use_io_uring")]
        let listener = create_tokio_uring_listener(address, port, server_config.backlog);

    #[cfg(not(feature = "use_io_uring"))]
    let listener = {
        let addr_str = format!("{}:{}", address, port);
        let socket_addr = addr_str.to_socket_addrs().unwrap().next().expect("Invalid address");
        let socket = match &socket_addr {
            SocketAddr::V4(_) => tokio::net::TcpSocket::new_v4(),
            SocketAddr::V6(_) => tokio::net::TcpSocket::new_v6(),
        }.expect("Failed to create socket");

        socket.set_reuseaddr(true).ok();
        socket.set_nodelay(get_server_config().nodelay).ok();
        #[cfg(all(
            unix,
            not(target_os = "solaris"),
            not(target_os = "illumos"),
            not(target_os = "cygwin"),
        ))]
        socket.set_reuseport(true).ok();
        socket.bind(socket_addr).expect("Bind failed");
        socket.listen(server_config.backlog).expect("Listen failed")
    };

    // 2. Resource & Security Setup
    #[cfg(feature = "thread_shared_struct")]
        let shared_struct = shared_factory().await;

    #[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send"), not(feature = "use_io_uring")))]
    if let Some(mut rx) = local_dist::take_receiver() {
        let matcher = matcher.clone();
        #[cfg(feature = "thread_shared_struct")]
        let shared_struct = shared_struct.clone();
        tokio::task::spawn_local(async move {
            while let Some((std_stream, peer_addr)) = rx.recv().await {
                if let Ok(tcp) = tokio::net::TcpStream::from_std(std_stream) {
                    let connection = ConnectionStream::new(WaterStream::TOStream(tcp), peer_addr);
                    let matcher = matcher.clone();
                    #[cfg(feature = "thread_shared_struct")]
                    let shared_struct = shared_struct.clone();
                    tokio::task::spawn_local(async move {
                        #[cfg(feature = "thread_shared_struct")]
                        serve_connection(connection, controller, shared_struct, matcher).await;
                        #[cfg(not(feature = "thread_shared_struct"))]
                        serve_connection(connection, controller, matcher).await;
                    });
                }
            }
        });
    }

    #[cfg(all(feature = "support_tls", feature = "use_io_uring"))]
    let (tls_config, is_secure) = {
        let mut tls_cfg = None;
        if let Some(cfg) = server_config.tls_certificate.as_ref() {
            if let Ok(gen) = tls::generate_tls_configurations(cfg) {
                tls_cfg = Some(Arc::new(gen));
            }
        }
        (tls_cfg, server_config.tls_ports.is_empty() || server_config.tls_ports.contains(port))
    };

    #[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
    let (tls_acceptor, is_secure) = {
        let mut acceptor = None;
        if let Some(cfg) = server_config.tls_certificate.as_ref() {
            if let Ok(gen) = tls::generate_tls_configurations(cfg) {
                acceptor = Some(TlsAcceptor::from(Arc::new(gen)));
            }
        }
        (acceptor, server_config.tls_ports.is_empty() || server_config.tls_ports.contains(port) )
    };

    #[cfg(feature = "debugging")]
    let connections_count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));


    loop {
        match listener.accept().await {

            Ok((stream, socket_addr)) => {
                #[cfg(feature = "on_accept_connection")]
                if let Some(on_accept) = server_config.on_accept_connection {
                    match on_accept(&stream, &socket_addr) {
                        PeerAction::Block => {
                            drop(stream);
                            continue;
                        }
                        PeerAction::Pass => {}
                    }
                }

                #[cfg(feature = "debugging")]
                connections_count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);

                // Clone shared handles for the spawned task
                let matcher = matcher.clone();
                #[cfg(feature = "thread_shared_struct")]
                 let shared_struct = shared_struct.clone();
                #[cfg(all(feature = "support_tls", feature = "use_io_uring"))]
                let tls_config = tls_config.clone();
                #[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
                 let tls_acceptor = tls_acceptor.clone();
                #[cfg(feature = "debugging")]
                    let connections_count = connections_count.clone();

                let handler_future = async move {
                    #[cfg(all(feature = "use_io_uring", unix))]
                    if server_config.nodelay {
                        use std::os::unix::io::AsRawFd;
                        let one: libc::c_int = 1;
                        unsafe {
                            libc::setsockopt(
                                stream.as_raw_fd(),
                                libc::IPPROTO_TCP,
                                libc::TCP_NODELAY,
                                (&one as *const libc::c_int).cast(),
                                std::mem::size_of::<libc::c_int>() as libc::socklen_t,
                            );
                        }
                    }

                    #[cfg(all(feature = "support_tls", feature = "use_io_uring"))]
                    if is_secure {
                        if let Some(cfg) = tls_config {
                            if let Ok(tls_stream) = tls::UringTlsStream::accept(stream, cfg).await {
                                let connection = ConnectionStream::new(
                                    WaterStream::TLS(Box::new(tls_stream)),
                                    socket_addr,
                                );
                                #[cfg(feature = "thread_shared_struct")]
                                serve_connection(connection, controller, shared_struct, matcher).await;
                                #[cfg(not(feature = "thread_shared_struct"))]
                                serve_connection(connection, controller, matcher).await;
                            }
                        }
                        #[cfg(feature = "debugging")]
                        connections_count.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                        return;
                    }

                    #[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
                    if is_secure {
                        if let Some(acc) = tls_acceptor {
                            if let Ok(Ok(tls_stream)) = tokio::time::timeout(
                                std::time::Duration::from_secs(10),
                                acc.accept(stream),
                            ).await {
                                let connection = ConnectionStream::new(
                                    WaterStream::TLS(Box::new(tls_stream)), socket_addr);
                                #[cfg(feature = "thread_shared_struct")]
                                serve_connection(connection, controller, shared_struct, matcher).await;


                                #[cfg(not(feature = "thread_shared_struct"))]
                                serve_connection(connection, controller, matcher).await;
                            }
                        }
                        #[cfg(feature = "debugging")]
                        connections_count.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                        return
                    }

                    // Plain HTTP path
                    let connection = ConnectionStream::new(WaterStream::TOStream(stream), socket_addr);
                    #[cfg(feature = "thread_shared_struct")]
                    serve_connection(connection, controller, shared_struct, matcher).await;
                    #[cfg(not(feature = "thread_shared_struct"))]
                    serve_connection(connection, controller, matcher).await;

                    #[cfg(feature = "debugging")]
                    connections_count.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                };

                // 5. Context-Aware Spawning
                #[cfg(feature = "use_tokio_send")]
                tokio::spawn(handler_future);

                #[cfg(not(feature = "use_tokio_send"))]
                {
                    #[cfg(feature = "use_io_uring")]
                    tokio_uring::spawn(handler_future);
                    #[cfg(not(feature = "use_io_uring"))]
                    tokio::task::spawn_local(handler_future);
                }

                // 6. Cooperative Yielding (Batching)
                // Prevents the accept loop from starving processing tasks under heavy load
                // accept_batch += 1;
                // if accept_batch >= 256 {
                //     accept_batch = 0;
                //     tokio::task::yield_now().await;
                // }
            }
            Err(e) => {
                match e.kind() {
                    std::io::ErrorKind::ConnectionReset
                    | std::io::ErrorKind::ConnectionAborted
                    | std::io::ErrorKind::Interrupted => {
                        tokio::task::yield_now().await;
                    }
                    _ => {
                        // Back off on resource exhaustion (e.g. EMFILE/ENFILE) to prevent a 100% CPU spin
                        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                    }
                }
            }
        }
    }
}


// This is the message sent over the channel
#[inline(always)]
async fn serve_connection<
    #[cfg(feature = "use_tokio_send")]
    Holder:Send + 'static,

    #[cfg(all(feature = "thread_shared_struct",not(feature = "use_tokio_send")))]
    SHARED:Clone,


    #[cfg(all(feature = "thread_shared_struct",feature = "use_tokio_send"))]
    SHARED:Clone + Send + 'static,
    #[cfg(not(feature = "use_tokio_send"))]
    Holder,
    const HS:usize,const QS:usize,>
(connection:ConnectionStream,
 #[cfg(feature = "thread_shared_struct")]
 controller:&'static  CapsuleWaterController<Holder,SHARED,HS,QS>,
 #[cfg(not(feature = "thread_shared_struct"))]
 controller:&'static  CapsuleWaterController<Holder,HS,QS>,
 #[cfg(feature = "thread_shared_struct")]
 shared_factory:SHARED,
 #[cfg(feature = "thread_shared_struct")]
 matcher:Matcher<Holder,SHARED,HS,QS>,
 #[cfg(not(feature = "thread_shared_struct"))]
 matcher:Matcher<Holder,HS,QS>
){
    #[cfg(feature = "thread_shared_struct")]
    connection.serve(controller,shared_factory.clone(),matcher).await;
    #[cfg(not(feature = "thread_shared_struct"))]
    connection.serve(controller,matcher).await;
}
