use std::future::Future;
use std::pin::Pin;
use water_http::server::{ ServerConfigurations};
use water_http::{InitControllersRoot, WaterController};


InitControllersRoot! {
    name:MAIN_ROOT,
    holder_type:MainHolderType,
    shared_type:u8,
}
type MainHolderType = CHolder;
#[derive(Debug,Clone)]
pub struct CHolder {
    pub user:Option<std::collections::HashMap<String,String>>,

}

fn main() {

    // when debugging feature enabled
    #[cfg(feature = "debugging")]
    {
        let subscriber  = tracing_subscriber::FmtSubscriber::builder()
            .with_max_level(tracing::Level::DEBUG)
            .finish();
        tracing::subscriber::set_global_default(subscriber)
            .expect("no thing");
    }


    let mut config = ServerConfigurations::bind("0.0.0.0",8084);
    config.worker_threads_count = 2;
    water_http::RunServer!(
        config,
        MAIN_ROOT,
        MainController,
        build_shared
    );
}

fn build_shared()->Pin<Box<dyn Future<Output = u8>>>{
    Box::pin( async { 0 })
}




WaterController! {
    holder -> crate::MainHolderType,
    shared -> u8,
    name -> MainController,
    functions -> {
        GET => / => main(context)async {
            response!(context -> "hello world");
        }


        GET -> hello -> h(context){
            _= context.send_str("hello").await;
        }

        POST => echo => echo_body(context) async {
            let body_len = match context.get_body_full_bytes().await {
                Ok(Some(body)) => body.len(),
                Ok(None) => 0,
                Err(_) => {
                    _ = context.send_status_code_as_final_response(
                        water_http::http::status_code::HttpStatusCode::BAD_REQUEST
                    ).await;
                    return;
                }
            };
            let response = format!("bytes={body_len}");
            _ = context.send_string_slice(&response).await;
        }
    }
}
