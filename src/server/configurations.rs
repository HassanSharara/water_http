use std::collections::HashMap;
#[cfg(feature = "debugging")]
use tracing::error;
#[cfg(feature = "auto_encode_response")]
use crate::server::encoding::{EncodingConfigurations};

pub (crate) const EACH_REQUEST_BODY_READING_BUFFER:usize = 1024 * 4;
// pub (crate) const EACH_REQUEST_BODY_WRITING_BUFFER:usize = 1024*4;
pub (crate) const READING_BUF_LEN:usize = 1024 * 4;
pub (crate) const WRITING_BUF_LEN:usize = 1024 * 8;
pub (crate) const WRITING_FILES_BUF_LEN:usize = 1024*50;



/// for saving all  named Routes
pub (crate) static mut ___ALL_ROUTES:Option<HashMap<String,String>> = None;

/// for retrieving named routes like
/// GET_categories_post => / => XX(context) async {
/// }
///
///in this example ("categories_post") is the name of this route , so we could call
/// our function [get_route] and parse "categories_post" as our parameter
#[allow(static_mut_refs)]
#[doc(hidden)]
pub fn get_route(key:&str,mut params:Option<HashMap<&str,&str>>)->Option<String>{
   unsafe {
       match ___ALL_ROUTES.as_ref() {
           None => {}
           Some(___a) => {
               if let Some(route) = ___a.get(key) {
                   let mut route = route.to_string();
                   loop {
                       if let Some(f_index) = route.find("{") {
                           if let Some(s_index) = (&route[f_index..]).find("}") {
                               let param = &route[f_index+1..s_index];
                               match params {
                                   None => {
                                       #[cfg(feature = "debugging")]
                                       error!("you should provide {param} with your given route {key}");
                                       return None
                                   }
                                   Some(ref mut all_params) => {
                                       if let Some(k) = all_params.get(param) {
                                           let param = param.to_string();
                                           route = route.replace(&format!("{}{}{}","{",param,"}"),*k);
                                           all_params.remove(param.as_str());
                                           continue;
                                       } else {
                                           return None;
                                       }
                                   }
                               }
                           } else {break;}
                       } else {break;}

                   }
                   match params {
                       None => {}
                       Some( p) => {
                           for (index,(key,value)) in p.iter().enumerate() {
                               if index==0 {route.push_str("?");}
                               else { route.push_str("&"); }
                               route.push_str(&format!("{key}="));
                               route.push_str(value);
                           }
                       }
                   }
                   return Some(route)
               }
           }
       }

   }
    None
}
#[allow(static_mut_refs)]
pub (crate) fn push_named_route(name:String,route:String){
    unsafe  {
        match ___ALL_ROUTES.as_mut() {
            None => {
                let mut map = HashMap::new();
                map.insert(name,route);
                ___ALL_ROUTES = Some(map);
            }
            Some(map ) => {
                map.insert(name,route);
            }
        }
    }
}

/// specify the strict role for the server
/// to detect who is connecting our server and who is not
pub enum RestrictionRule {

    ///
    /// when you specify  restricted ips
    /// the server will only allow these ip address to connect
    /// and abort others
    ///

    OnlyAllowedIps(Vec<String>),

    ///
    /// when you specify  blacklist ips
    /// the server will reject serving them
    /// notice that when you specify
    ///
    BlacklistIps(Vec<String>),
}

#[cfg(all(feature = "on_accept_connection", not(feature = "use_io_uring")))]
pub type ServerTcpStream = tokio::net::TcpStream;

#[cfg(all(feature = "on_accept_connection", feature = "use_io_uring"))]
pub type ServerTcpStream = tokio_uring::net::TcpStream;

#[cfg(feature = "on_accept_connection")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeerAction {
    Pass,
    Block,
}

#[cfg(feature = "on_accept_connection")]
pub type OnAcceptCallback = for<'a> fn(&'a ServerTcpStream, &'a std::net::SocketAddr) -> PeerAction;

/// a struct for configurations of the server
/// we could specify which port we are listening to
/// and who is going to connect to your server and who is restricted
/// , where the public files exist
/// , do you need to even check on these public files or not
/// , setting tls connection configuration
/// specify the tls ports and threshold of encoding data algorithm
/// and also specify the important headers to retrieve for optimizing requests while
/// handling a lot of them
pub struct ServerConfigurations {
    ///
    ///
    /// - set the address that your server need to bind
    /// and also the ports with them for examples [0.0.0.0:80]
    /// or [0.0.0.0:443] as tls port
    ///
    ///
    pub addresses:Vec<(String,u16)>,


    /// worker threads count means the number of threads that tokio runtime would
    /// spawn for handling async tasks which includes handling incoming requests
    /// the default value is the number of cpu cores in your system
    /// you could set it to any value that you want,
    /// but it is recommended to set it to the number of cpu cores
    pub worker_threads_count:usize,

    /// - specifying which ip to accept connection and which not
    pub restricted_ips:Option<RestrictionRule>,


    #[cfg(feature = "auto_encode_response")]
    /// http encoding configurations ,
    /// which takes [EncodingConfigurations] struct
    /// # Note :
    /// the default value for encoding logic [`EncodingLogic::None`]
    pub (crate) responding_encoding_configurations:EncodingConfigurations,

    #[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
    /// - if you need your server to support tls or ssl encryption
    /// just provide the path of your [private.key] and [certificate.cer]
    /// and also you can provide [ca_bundle.cert]
    /// and then let the framework do the rest implementations with
    /// the fastest results
    pub tls_certificate:Option<TLSCertificate>,

    /// by enabling core affinity it is simply let every single thread bind to single core without
    /// letting operating system scheduling across multiple cores which decrease cache usage and increase performance depending on
    /// the env that you are working on
    pub core_affinity:bool,


    pub nodelay:bool,


    #[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
    /// - specify where should the system apply tls protocol on which ports
    /// the default value is ['443']
    pub tls_ports:Vec<u16>,

    /// how many listeners
    pub listeners_count:usize,
    pub max_buffer_size_for_cache_reading_buffers:usize,
    pub max_buffer_size_for_cache_writing_buffers:usize,
    pub max_buffer_size_for_cache_body_buffers:usize,
    /// Capacity threshold above which a reading buffer is shrunk back to `default_read_buffer_size`.
    pub shrink_reading_buffer_threshold:usize,
    /// Capacity threshold above which a writing buffer is shrunk back to `default_write_buffer_size`.
    pub shrink_writing_buffer_threshold:usize,
    /// Capacity threshold above which a body buffer is shrunk back to `default_body_buffer_size`.
    pub shrink_body_buffer_threshold:usize,

    /// default buffer size for initiating buffer for reading
    pub default_read_buffer_size:usize,
    /// default buffer size for initiating buffer for writing
    pub default_write_buffer_size:usize,
    /// default buffer size for initiating buffer for requests body
    pub default_body_buffer_size:usize,
    /// how many cached buffers for each type of buffer
    pub max_cached_buffers_count:usize,
    /// default buffer size for initiating buffer for writing and writing
    ///backlog defines the maximum number of pending connections are queued by the operating system at any given time. Connection are removed from the queue with accepting connection from tcp listener When the queue is full, the operating-system will start rejecting connections.
    pub backlog:u32,
    /// defining the max size for handling single request
    pub max_request_size:usize,
    /// defining the max size for handling request body
    pub max_body_size:usize,
    #[cfg(feature = "apply_serving_request_timeout")]
    pub max_request_timeout_in_seconds:u64,
    // /// setting the max headers length will specify how many headers we would read from incoming request
    // /// and the reason why we use fixed length because we need to make the allocation in the Stack
    // /// so that would give us a very fast request header reading and also for safety
    // /// as some malicious requests could have very long headers count which helping them to distract your web server
    // pub max_http1_headers_length:usize,
    // /// defining how many queries could we may serve in incoming request
    // /// and those just the queries subjected by incoming request path
    // /// # For Example :
    // /// https://wwww.example.com/post?id=1&name=2
    // /// as you see in these examples we have just two queries count
    // pub max_http1_query_length:usize,
    #[cfg(feature = "on_accept_connection")]
    /// callback function to inspect or filter incoming TCP connections upon accept
    pub on_accept_connection: Option<OnAcceptCallback>,
}

#[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
/// - struct for parsing tls certificates resources files paths
///  to  [ServerConfigurations]
pub struct TLSCertificate {
    pub tls_cert:String,
    pub tls_key:String,
    pub tls_ca_bundle:Option<String>,
}



/// - configurations methods
impl ServerConfigurations {

    ///  returning default server configurations
    ///  - default port = 80
    ///  - threshold_for_encoding_response = 4000000 -> for detecting when to call encoding large data when responding to clients
    ///  - tls_ports = vec![443]
    /// # return [ ServerConfigurations]
    ///
    pub fn default()->Self {
        let worker_threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        ServerConfigurations{
            addresses:vec![("0.0.0.0".to_string(),80),],
            #[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
            tls_certificate:None,
            core_affinity:false,
            restricted_ips:None,
            #[cfg(feature = "auto_encode_response")]
            responding_encoding_configurations:EncodingConfigurations::default(),
            #[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
            tls_ports:vec![],
            backlog:4096,
            max_request_size:100_000_000,
            max_body_size:1024 * 10,
            listeners_count:1,
            max_buffer_size_for_cache_reading_buffers: READING_BUF_LEN,
            max_buffer_size_for_cache_writing_buffers: WRITING_BUF_LEN,
            shrink_reading_buffer_threshold: 512 * 1024,
            shrink_writing_buffer_threshold: 512 * 1024,
            shrink_body_buffer_threshold: 512 * 1024,
            #[cfg(feature = "apply_serving_request_timeout")]
            max_request_timeout_in_seconds:20,
            worker_threads_count:worker_threads,
            default_read_buffer_size:READING_BUF_LEN,
            default_write_buffer_size:WRITING_BUF_LEN,
            default_body_buffer_size:EACH_REQUEST_BODY_READING_BUFFER,
            max_cached_buffers_count:256,
            #[cfg(feature = "on_accept_connection")]
            on_accept_connection: None,
            max_buffer_size_for_cache_body_buffers: EACH_REQUEST_BODY_READING_BUFFER,
            nodelay: true,
        }
    }


    #[cfg(feature = "auto_encode_response")]
    /// set config encoding configurations
    /// when framework responding to client
    ///
    /// if the client sent that`s he is accepting some encoding algorithms like  gzip,deflate,brotli,zstd
    /// example : inside headers "Accept-Encoding": deflate,brotli
    ///
    /// the server then may would encode the response
    /// and this decision depends on your configuration
    /// ,so you need to set [EncodingConfigurations]
    pub fn set_response_encoding_configuration(&mut self,conf:EncodingConfigurations){
        self.responding_encoding_configurations = conf;
    }


    /// for changing how many listeners would be start
    pub fn set_listeners_count(&mut self,c:usize){
        self.listeners_count = c;
    }
    pub fn set_nodelay(&mut self,c:bool){
        self.nodelay = c;
    }
    ///
    /// # setting role to connect the server
    /// this role would be a type of `WaterIpAddressesRestriction`
    ///
    pub fn set_restriction_to_ips(&mut self,roll:RestrictionRule){
        self.restricted_ips = Some(roll);
    }

    #[cfg(feature = "on_accept_connection")]
    /// Set a callback function to inspect each accepted TCP connection.
    /// Return `PeerAction::Pass` to continue processing the connection,
    /// or `PeerAction::Block` to immediately reject and drop it.
    pub fn set_on_accept_connection(&mut self, callback: OnAcceptCallback) {
        self.on_accept_connection = Some(callback);
    }

    #[cfg(feature = "on_accept_connection")]
    /// Set a callback function to inspect each accepted TCP connection.
    /// Return `PeerAction::Pass` to continue processing the connection,
    /// or `PeerAction::Block` to immediately reject and drop it.
    pub fn on_accept_connection(&mut self, callback: OnAcceptCallback) {
        self.on_accept_connection = Some(callback);
    }

    /// enable cpu affinity or core affinity which pin every single thread to single core from available cores
    pub fn enable_core_affinity(&mut self){
        self.core_affinity = true;
    }
    #[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]

    /// # creating [TLSCertificate] from certificate path and private key path
    /// - (optional) also you could provide bundle path
    pub fn set_tls_certificate(&mut self,cert_path:&str,key_path:&str,bundle:Option<String>){
        self.tls_certificate = Some(
            TLSCertificate {
                tls_cert:cert_path.to_string(),
                tls_key:key_path.to_string(),
                tls_ca_bundle:bundle
            }
        );
    }

    /// # when you want to listen to multiple ports at the default ip
    /// it would be a good option also for ssl or tls cause all of them are listening at port 443
    pub fn bind_multi_ports(ports:Vec<u16>)->Self {
        let mut  addresses = Vec::<(String,u16)>::new();
        for port in ports {
            addresses.push(("0.0.0.0".to_string(),port));
        }
        Self::bind_multi_addresses(addresses)
    }

    /// # when you want to bind to single port
    /// when your server need to listen to one single port
    /// at the default ip address which it 0.0.0.0
    pub fn bind_port(port:u16)->Self {
        Self::bind("0.0.0.0",port)
    }

    /// # when you want to bind to single ip address with a single port
    /// it used to bind to custom ip address like 127.0.0.1 with custom single port like 8888
    pub fn bind(link:&str,port:u16)->Self{
        ServerConfigurations {
            addresses:vec![(link.to_string(),port)],
            ..Self::default()
        }
    }


    /// # when you want to bind to multiple custom address with multiple custom ports
    /// it used when you have multiple networks,and you want to listen to custom set of them
    pub fn bind_multi_addresses(links:Vec<(String,u16)>)->Self{
        ServerConfigurations {
            addresses:links,
            ..Self::default()
        }
    }
}

#[cfg(all(test, feature = "on_accept_connection"))]
mod tests {
    use super::*;

    fn sample_pass_callback(_stream: &ServerTcpStream, _addr: &std::net::SocketAddr) -> PeerAction {
        PeerAction::Pass
    }

    fn sample_block_callback(_stream: &ServerTcpStream, _addr: &std::net::SocketAddr) -> PeerAction {
        PeerAction::Block
    }

    #[test]
    fn test_on_accept_connection_config() {
        let mut config = ServerConfigurations::bind("127.0.0.1", 8080);
        assert!(config.on_accept_connection.is_none());

        config.set_on_accept_connection(sample_pass_callback);
        assert!(config.on_accept_connection.is_some());

        config.on_accept_connection(sample_block_callback);
        assert!(config.on_accept_connection.is_some());
    }
}
