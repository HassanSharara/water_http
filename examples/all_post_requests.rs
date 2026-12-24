
use std::collections::HashMap;
#[cfg(feature = "debugging")]
use tracing::debug;
use water_http::server::{HttpContext, MiddlewareResult, ServerConfigurations};
use water_http::{functions_builder, InitControllersRoot, WaterController};
use water_http::http::{HttpSenderTrait, ResponseData};
use water_http::http::request::{DynamicBodyMap, DynamicBodyMapTrait, HttpGetterTrait, IBodyChunks, ParsingBodyMechanism, ParsingBodyResults};
use water_http::http::status_code::HttpStatusCode;


InitControllersRoot! {
    name:MAIN_ROOT,
    holder_type:MainHolderType,
}
type MainHolderType = CHolder;

#[derive(Debug)]
pub struct CHolder {
    pub user:Option<HashMap<String,String>>,

}

fn main() {

    #[cfg(any(feature = "debugging",feature = "count_connection_parsing_speed"))]
    {
        let subscriber  = tracing_subscriber::FmtSubscriber::builder()
            .with_max_level(tracing::Level::DEBUG)
            .with_max_level(tracing::Level::TRACE)
            .finish();
        tracing::subscriber::set_global_default(subscriber)
            .expect("no thing");
    }

    let   config = ServerConfigurations::bind("0.0.0.0",8084);
    // if you want to make it tls configure you need to make config mut
    // let mut config
    // and then -->
    // config.set_tls_certificate(
    //     "./cert/cert.pem",
    //     "./cert/key.pem",
    //     None
    // );
    water_http::RunServer!(
        config,
        MAIN_ROOT,
        MainController
    );
}

WaterController! {
    holder -> super::MainHolderType,
    name -> MainController ,
    functions -> {

        hello(c){_=c.send_str("Hello, World!").await}
        GET -> "/" -> g(context) {
            _= context.send_str("Ok").await;
        }
        POST -> "/" -> n(context) [super::baseline11]

        POST -> "submit-form" -> url_encoded(context)[super::url_encoded]
        POST -> "upload" -> upload(context)[super::upload]
        POST -> "transfer-chunked" -> handle_chunked(context) [super::handle_chunked]
        POST -> "upload-bin" -> upload_bin(context) [super::upload_bin]
        POST -> "baseline11" -> baseline11(context) [super::baseline11]
    }

    middleware -> (context {

        if context.auto_solve_conflicts().await.is_err(){
            return     super::MiddlewareResult::Stop;
        }
            super::MiddlewareResult::Pass

    })
}


async fn baseline11<H: Send, const HS: usize, const QS: usize>(ctx: &mut HttpContext<'_, H, HS, QS>) {

    let bytes =
    match  ctx.get_body_full_bytes().await {
        Ok(Some(bytes)) => {bytes}
        _ => {
            let _ = ctx.send_str("err").await;
            return
        }
    };

    let bytes = unsafe{
        std::slice::from_raw_parts(bytes.as_ptr() , bytes.len() )
    };
    // if let Some(te) = ctx.get_from_headers("Transfer-Encoding") {
    //     if bytes.is_empty() && te.contains("chunked") {
    //         _= ctx.send_status_code_as_final_response(HttpStatusCode::BAD_REQUEST).await;
    //         return
    //     }
    // }

    #[cfg(feature = "debugging")]
    {
        let path = ctx.path().to_string();
        debug!("the body bytes is for {path} {:?}",String::from_utf8_lossy(bytes));
    }
    let mut sender = ctx.sender();
    _=sender.send_data_as_final_response(ResponseData::Slice(bytes)).await;
}


async fn upload_bin<H:Send,const HS:usize,const QS:usize>(g:&mut HttpContext<'_,H,HS,QS> ){
    #[cfg(feature = "debugging")]
    {
        tracing::info!("upload binary request invoked");
    }
    let mut gf = g.getter();
    let puller = gf.get_body().await;
    // println!("res is {:?}",puller);
    if let ParsingBodyResults::Chunked(IBodyChunks::Bytes(mut puller)) = puller {
        if puller.on_chunk(|data|{
             println!("binary data is {:?}",String::from_utf8_lossy(data));
            return Ok(());
        }).await.is_ok() {
            println!("sending response from bytes puller");
            _= g.send_str("success").await;
            return;
        }
    }
    else if let ParsingBodyResults::FullBody(
    water_http::http::request::IBody::Bytes(_b)
    ) = puller {
        _= g.send_str("Success").await;
    }
    _= g.send_str("Failed").await;
}

functions_builder!{


    fn upload(context) {
        let mut  body = context.getter();
        let b = body.get_body_by_mechanism(ParsingBodyMechanism::FormData).await;
        if let ParsingBodyResults::Chunked(IBodyChunks::FormData(mut m)) = b {
            _=m.on_field_detected(|f,data,is_last|{
                println!("field detected {:?} (is_last={is_last}) while data is {:?}",f.content_disposition_name(),String::from_utf8_lossy(data));
                Ok(None)
            }).await;
            println!("sending response  ");
            _= context.send_str("success").await;
            return
        }
        _= context.send_status_code_as_final_response(HttpStatusCode::INTERNAL_SERVER_ERROR).await;
    }

    fn url_encoded(context) {

        let body = context.get_body_map().await;

        println!("url encoded called {:?}",body);
        if let Ok( body_map ) = body {
            if let DynamicBodyMap::Xww(x_map ) = body_map {
                println!("body is {:?}",x_map.all());
                _= context.send_str("success").await;
                return
            }
        }
        _=context.send_status_code_as_final_response(HttpStatusCode::INTERNAL_SERVER_ERROR).await;
    }


    async fn handle_chunked(context){
        #[cfg(not(feature = "accept_transfer_chunked"))]
        {
            _= context.send_str("you should apply feature ( accept_transfer_chunked ) ").await;
            return
        }
        #[cfg(feature = "accept_transfer_chunked")]
        {
            use water_http::http::request::{ParsingBodyResults,IBodyChunks,HttpGetterTrait,ParsingBodyMechanism};
        let mut getter = context.getter();
        if let ParsingBodyResults::Chunked(IBodyChunks::Chunked(mut chunk_reader)) =  getter.get_body_by_mechanism(ParsingBodyMechanism::ChunkedTransferEncoding).await {
            if             chunk_reader.on_chunk_detected(|chunk,data|{
                println!("chunk index is {} while chunk size is {}",chunk.index,chunk.chunk_size);
                println!("incoming chunk data length : {} for chunk index {} ",data.len(),chunk.index);
                // if you not have async task on each chunk you could simply return Ok(None)
                Ok(Some(Box::pin(async {
                    Ok(())
                })))
            }).await.is_ok() {

                _=context.send_str("success").await;

                return
            }
        }
        _= context.send_status_code_as_final_response(HttpStatusCode::INTERNAL_SERVER_ERROR).await;
           return
        }

        }
}



