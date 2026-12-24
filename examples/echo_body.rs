use water_http::{InitControllersRoot, RunServer, WaterController};
use water_http::http::{HttpSenderTrait, ResponseData};
use water_http::http::status_code::HttpStatusCode;
use water_http::server::ServerConfigurations;

InitControllersRoot! {
    name: ROOT,
    holder_type: Holder,
}

type Holder = u8;

fn main() {
    let config = ServerConfigurations::bind("0.0.0.0", 8080);
    RunServer!(config, ROOT, EchoController);
}

WaterController! {
    holder -> super::Holder,
    name -> EchoController,
    functions -> {
        POST => echo => echo(context) {
            // Copy the body so `context` can be borrowed again to reply.
            let body = match context.get_body_full_bytes().await {
                Ok(Some(bytes)) => bytes.to_vec(),
                _ => {
                    _ = context.send_status_code_as_final_response(super::HttpStatusCode::BAD_REQUEST).await;
                    return
                }
            };
            eprintln!("echo: read {} bytes", body.len());
            let mut sender = context.sender();
            sender.set_header_ef("Content-Type", "application/octet-stream");
            if sender.send_data_as_final_response(super::ResponseData::Slice(&body)).await.is_err() {
                eprintln!("echo: send failed");
            }
        }
    }
}