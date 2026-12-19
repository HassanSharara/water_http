
use water_http::server:: ServerConfigurations;
use water_http::{InitControllersRoot, WaterController};

type MainHolderType = u8;
InitControllersRoot!{
    name:MAIN_ROOT,
    holder_type:MainHolderType,
}
 fn main() {
    let  config = ServerConfigurations::bind("127.0.0.1",8084);
    water_http::RunServer!(
        config,
        MAIN_ROOT,
        MainController
    );
}




WaterController! {
    holder -> crate::MainHolderType,
    name -> MainController,
    functions -> {
        GET => / => main(context) async {
            _= context.send_str("hello world").await;
        }

        inject(context){

            let mut sender = context.sender();
            sender.send_status_code(http::status_code::HttpStatusCode::OK);
            sender.set_header_ef("Content-Length",11);
            _=sender.extend_write_buffer(b"\r\nHello World");
        }
      
        
        
        POST => / =>main_post(context)async {
            _= context.send_str("hello world from post method").await;
        }
        GET => check/{id}/name => name(context) async {
            let res = format!("hello name {id}");
            _= context.send_string_slice(&res).await;
        }

    }

}




