
use water_http::{RunServer,WaterController,InitControllersRoot};

InitControllersRoot!{
        ROOTTYPE,
       RootControllersType
}
pub type RootControllersType = u8;

 fn main() {
    let configs = water_http::server::ServerConfigurations::bind("0.0.0.0",8084);
    RunServer!(
      configs,
        ROOTTYPE,
        MainController
    );
}


WaterController! {
    holder -> super::RootControllersType,
    name -> MainController,
    functions -> {
        // the first and the fastest way
        GET -> / -> file(context) async {
            response!(context file ->"./public/text/test1.txt");
        }

        GET => v2 => file2(context) async {
            let  sender = http::FileRSender::new("./public/text/test1.txt");
            _= context.send_file(
                sender
            ).await;
        }

        GET => v3 => file3(context) async {
            let mut sender = context.sender();
            let mut file = http::FileRSender::new("./public/text/test1.txt");
            // when you need to modify each chunk
            file.set_edit_each_chunk(
                |c|{
                    for byte in c {
                        *byte = b'y';
                    }
                }
            );
            _= sender.send_file(file).await;
        }

        GET => v4 => download(context) async {
            // the difference between serving file and download is serving file automatically serve
            // like streaming the videos while download will always set content disposition to attachment which will always trigger downloading at
            // client side
            response!(context download -> "./public/text/test1.txt");
        }

        GET => v5 => encode(context) async {
    // this requires the encode_files feature
    let path = "./public/text/test1.txt";
    let size = std::fs::metadata(path).map(|m| m.len() as usize).unwrap_or(0);

    let range = context
        .get_from_headers("Range")
        .and_then(|h| super::parse_range(&h, size));

    if let Some(Err(())) = range {
        context
            .send_status_code_as_final_response(
                http::status_code::HttpStatusCode::RANGE_NOT_SATISFIABLE,
            )
            .await;
    } else {
        response!(context file -> "./public/text/test1.txt" => |fr| {
            fr.when_files_size_should_be_encoded(2);
            if let Some(Ok((start, end))) = range {
                fr.set_bytes_range(Some(start), Some(end));
            }
        });
    }
}
    }
}

/// None: no usable range, send the whole file
/// Some(Err): answer 416
/// Some(Ok((start, end))): end is exclusive
fn parse_range(header: &str, size: usize) -> Option<Result<(usize, usize), ()>> {
    let (a, b) = header.strip_prefix("bytes=")?.split_once('-')?;
    if a.is_empty() {
        // bytes=-5 means the last 5 bytes
        let n: usize = b.parse().ok()?;
        return Some(if n == 0 { Err(()) } else { Ok((size.saturating_sub(n), size)) });
    }
    let start: usize = a.parse().ok()?;
    let end = if b.is_empty() {
        size
    } else {
        let last: usize = b.parse().ok()?;
        if last < start { return None; }
        last.saturating_add(1).min(size)
    };
    Some(if start >= size { Err(()) } else { Ok((start, end)) })
}