

// #[inline(always)]
// async fn handle_h1_connections
// <
//     #[cfg(feature = "use_tokio_send")]
//     Holder:Send + 'static,
//     #[cfg(not(feature = "use_tokio_send"))]
//     Holder,
//     #[cfg(all(feature = "thread_shared_struct",not(feature = "use_tokio_send")))]
//     SHARED:Clone,
//
//
//     #[cfg(all(feature = "thread_shared_struct",feature = "use_tokio_send"))]
//     SHARED:Clone + Send + 'static,
//     const HS:usize,
//     const QS:usize,>
// (stream:&mut HttpStream,peer:&SocketAddr,
//  #[cfg(feature = "thread_shared_struct")]
//  _controller:&'static  CapsuleWaterController<Holder,SHARED,HS,QS>,
//  #[cfg(not(feature = "thread_shared_struct"))]
//  _controller:&'static  CapsuleWaterController<Holder,HS,QS>,
//  #[cfg(feature = "thread_shared_struct")]
//  shared_factory:SHARED,
//  #[cfg(feature = "thread_shared_struct")]
//  matcher:Matcher<Holder,SHARED,HS,QS>,
//  #[cfg(not(feature = "thread_shared_struct"))]
//  matcher:Matcher<Holder,HS,QS>
//
//
// {
//
//     use crate::server::io::buf::{PooledWaterBuffer,PooledBufferType as BufType};
//     let mut er_pool = PooledWaterBuffer::new(BufType::Body);
//     let mut rb_pool = PooledWaterBuffer::new(BufType::Read);
//     let mut wb_pool = PooledWaterBuffer::new(BufType::Write);
//     let er  = er_pool.take_inner();
//     let rb  = rb_pool.take_inner();
//     let wb  = wb_pool.take_inner();
//     #[cfg(not(feature = "use_io_uring"))]
//     {
//         use futures::FutureExt;
//
//         let mut each_request_body_reading_buffer =
//             BodyReadingBuffer::new(er);
//         let mut reading_buffer = rb;
//         let mut response_buffer = wb;
//
//
//         'main_loop: loop {
//             reserve_buf(&mut reading_buffer);
//
//             let read_size: usize = match stream.poll_read(&mut reading_buffer).now_or_never() {
//                 None => {
//                     if !response_buffer.is_empty() {
//                         if handle_responding(&mut response_buffer, stream).await.is_err() {
//                             break 'main_loop;
//                         }
//                     }
//                     match stream.read(&mut reading_buffer).await {
//                         Ok(n)  => n,
//                         _ => break 'main_loop, // Connection closed or error
//                     }
//                 }
//                 // Case B: Data was already sitting in the OS buffer
//                 Some(Ok(n)) => n,
//                 Some(Err(_)) => break 'main_loop,
//             };
//             {
//                 #[cfg(feature = "debugging")]
//                 {
//                     debug!("new red data is {:?}",String::from_utf8_lossy(reading_buffer.chunk()));
//                 }
//                 // when connection is closed
//                 if read_size == 0 {
//                     if !response_buffer.is_empty() {
//                         _=handle_responding(&mut response_buffer,stream).await
//                     }
//                     break 'main_loop;
//                 }
//                 reading_buffer.advance_mut(read_size);
//
//
//
//
//                 loop {
//                     let buf_bytes = reading_buffer.chunk();
//
//                     #[cfg(feature = "debugging")]
//                     {
//                         tracing::info!("the new red data is {}",String::from_utf8_lossy(buf_bytes))
//                     }
//
//                     if buf_bytes.is_empty() { break }
//                     #[cfg(feature = "count_connection_parsing_speed")]
//                         let t1 = std::time::SystemTime::now();
//
//                     let request =
//                         IncomingRequest::<HS,QS>::new(buf_bytes);
//                     #[cfg(feature = "count_connection_parsing_speed")]
//                     {
//                         let t2 = std::time::SystemTime::now();
//                         let dif = t2.duration_since(t1);
//                         println!("request from {:?}  parsed in  {:?}",peer,dif);
//
//                     }
//
//
//                     match request {
//                         FormingRequestResult::Success(request) => {
//
//                             #[cfg(feature = "debugging")]
//                             {
//                                 debug!("new request has been received ");
//                             }
//
//                             let total_request_size = request.get_total_headers_length();
//
//                             if let Some(cl) = request.content_length() {
//                                 let config = get_server_config().max_request_size;
//                                 if *cl + total_request_size  >  config {
//                                     let response = b"HTTP/1.1 413 Payload Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
//                                     let _ = stream.write_all(response).await;
//                                     break 'main_loop;
//                                 }
//                             }
//                             let left_bytes = &buf_bytes[total_request_size..];
//                             #[cfg(feature = "debugging")]
//                             debug!("left bytes {:?}",String::from_utf8_lossy(left_bytes));
//                             #[cfg(feature = "thread_shared_struct")]
//                                 let mut context = HttpContext::<Holder,SHARED, HS, QS>::new(
//                                 Protocol::Http1(Http1Context::new(stream,
//                                                                   &mut response_buffer,
//                                                                   &mut each_request_body_reading_buffer,
//                                                                   left_bytes,
//                                                                   request)),
//                                 peer
//                             );
//
//                             #[cfg(not(feature = "thread_shared_struct"))]
//                                 let mut context = HttpContext::<Holder, HS, QS>::new(
//                                 Protocol::Http1(Http1Context::new(
//                                     stream,
//                                     &mut response_buffer,
//                                     &mut each_request_body_reading_buffer,
//                                     left_bytes,
//                                     request
//                                 )
//                                 ),
//                                 peer
//                             );
//
//                             #[cfg(feature = "thread_shared_struct")]
//                             {
//                                 context.thread_shared_struct = Some(shared_factory.clone());
//                             }
//
//                             #[cfg( feature = "count_connection_parsing_speed")]
//                                 let t1 = std::time::SystemTime::now();
//
//
//                             _= match  context.serve_ef(matcher.clone()).await {
//
//                                 ServingRequestResults::Stop => { break 'main_loop; }
//
//                                 ServingRequestResults::Done => {
//
//                                     #[cfg( feature = "count_connection_parsing_speed")]
//                                     {
//                                         let end = std::time::SystemTime::now();
//                                         println!("request from {:?}  served in {:?}",
//                                                  peer,
//                                                  end.duration_since(t1)
//                                         );
//                                     }
//
//                                     #[cfg(not(feature = "never_close_connections"))]
//                                     {
//
//
//                                         let connection = context.get_from_headers("Connection").unwrap_or(
//                                             Cow::Borrowed("")
//                                         );
//
//                                         #[cfg(not(feature = "close_if_not_keep_alive"))]
//                                         {
//                                             if contains_ignore_ascii_case(connection.as_ref(),"Close") {
//                                                 if !response_buffer.is_empty() {
//                                                     _= flush_and_shutdown_write(&mut response_buffer,stream).await;
//                                                 }
//                                                 break 'main_loop;
//                                             }
//                                         }
//
//                                         #[cfg(feature = "close_if_not_keep_alive")]
//                                         {
//                                             if !contains_ignore_ascii_case(connection.as_ref(),"Keep-Alive") {
//                                                 if !response_buffer.is_empty() {
//                                                     _= crate::server::connection::handle_responding(&mut response_buffer, stream).await;
//                                                 }
//                                                 break 'main_loop;
//                                             }
//                                         }
//                                     }
//
//
//
//
//                                     let content_length = context.content_length();
//
//                                     match content_length {
//                                         None => {
//                                             #[cfg(feature = "accept_transfer_chunked")]
//                                             if let Some(h) = context.get_from_headers("Transfer-Encoding"){
//                                                 if h.contains("chunked") {
//                                                     drop(h);
//                                                     #[cfg(feature = "debugging")]
//                                                     {
//                                                         debug!("request completed by chunked");
//                                                     }
//                                                     reading_buffer.clear();
//                                                     each_request_body_reading_buffer.clear();
//                                                     continue;
//                                                 }
//                                             }
//
//                                             reading_buffer.advance(total_request_size);
//                                             if reading_buffer.is_empty() { reading_buffer.clear(); continue 'main_loop ;}
//                                             continue;
//                                         }
//                                         Some(content_length) => {
//
//                                             let content_length = *content_length;
//                                             reading_buffer.advance(total_request_size);
//                                             let mut rem = content_length;
//                                             if rem == 0 { continue }
//                                             // advancing reading buffer length if there is remaining
//                                             let read_buff_len = reading_buffer.len();
//                                             #[cfg(feature = "debugging")]
//                                             {
//                                                 tracing::info!("\
//                                                   \
//                                                   \
//                                                   consumed {}  advanced bytes : {} remaining after serving request with content length {} while reading\
//                                                    buffer is {} while extended bytes is {}"
//                                                       ,
//                                                       each_request_body_reading_buffer.bytes_red_by_buffer,
//                                                       each_request_body_reading_buffer.advanced_bytes,
//                                                     rem,
//                                                       read_buff_len,
//                                                       each_request_body_reading_buffer.extended_bytes,
//                                                   );
//                                             }
//
//
//                                             if read_buff_len > 0 {
//                                                 let td = rem.min(read_buff_len);
//                                                 rem -= td;
//                                                 reading_buffer.advance(td);
//                                                 if rem == 0 {
//                                                     each_request_body_reading_buffer.clear();
//                                                     continue
//                                                 }
//                                             }
//
//                                             #[cfg(feature = "debugging")]
//                                             {
//                                                 debug!("start advancing extended bytes which is {}",each_request_body_reading_buffer.extended_bytes);
//                                             }
//
//                                             while each_request_body_reading_buffer.extended_bytes > 0 {
//                                                 if each_request_body_reading_buffer.advanced_bytes > 0 {
//                                                     let td = each_request_body_reading_buffer.extended_bytes.min(
//                                                         each_request_body_reading_buffer.advanced_bytes
//                                                     );
//                                                     each_request_body_reading_buffer.extended_bytes -= td;
//                                                     each_request_body_reading_buffer.advanced_bytes -= td;
//                                                     continue
//                                                 }
//                                                 each_request_body_reading_buffer
//                                                     .advance(each_request_body_reading_buffer.extended_bytes);
//                                                 each_request_body_reading_buffer.advanced_bytes -=  each_request_body_reading_buffer.extended_bytes;
//                                                 each_request_body_reading_buffer.extended_bytes = 0;
//                                                 break
//                                             }
//
//                                             #[cfg(feature = "debugging")]
//                                             {
//                                                 debug!("end advancing extended bytes ! ");
//                                                 tracing::info!("\
//                                                   \
//                                                   \
//                                                   consumed {}  advanced bytes : {} remaining after serving request with content length {} while reading \
//                                                    buffer is {} while extended bytes is {} while body buffer len is {}"
//                                                       ,
//                                                       each_request_body_reading_buffer.bytes_red_by_buffer,
//                                                       each_request_body_reading_buffer.advanced_bytes,
//                                                       rem,
//                                                       reading_buffer.len(),
//                                                       each_request_body_reading_buffer.extended_bytes,
//                                                       each_request_body_reading_buffer.len(),
//                                                   );
//                                             }
//
//                                             if each_request_body_reading_buffer.advanced_bytes > 0 {
//                                                 let t = each_request_body_reading_buffer.advanced_bytes.min(rem);
//                                                 rem-=t;
//                                             }
//                                             if rem == 0 {
//                                                 reading_buffer.extend_from_slice(each_request_body_reading_buffer.chunk());
//                                                 each_request_body_reading_buffer.clear();
//                                                 continue
//                                             }
//                                             if each_request_body_reading_buffer.len() >  0 {
//                                                 let l = rem.min(each_request_body_reading_buffer.len());
//                                                 rem-=l;
//                                                 each_request_body_reading_buffer.advance(l);
//                                                 if rem == 0 {
//                                                     if each_request_body_reading_buffer.len() > 0 {
//                                                         reading_buffer.extend_from_slice(each_request_body_reading_buffer.chunk());
//                                                     }
//                                                     each_request_body_reading_buffer.clear();
//                                                     continue
//                                                 }
//                                             }
//                                             each_request_body_reading_buffer.clear();
//                                             #[cfg(feature = "debugging")]
//                                             {
//                                                 debug!("start draining remaining content length while rem is {rem}");
//                                             }
//                                             while rem > 0 {
//
//                                                 let r = match stream {
//                                                     #[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
//                                                     HttpStream::AsyncSecure(s) => {
//                                                         s.read(reading_buffer.chunk_mut()).await
//                                                     }
//                                                     HttpStream::Async(s) => {
//                                                         let r = s.read(reading_buffer.chunk_mut()).await;
//
//                                                         r
//
//                                                     }
//
//                                                 };
//                                                 if let Ok( r) = r {
//                                                     reading_buffer.advance_mut(r);
//                                                     let l = r.min(rem);
//                                                     rem -= l;
//                                                     reading_buffer.advance(l);
//                                                 } else {                         break 'main_loop; }
//                                             }
//                                             #[cfg(feature = "debugging")]
//                                             {
//                                                 debug!("[end] draining remaining content length");
//                                             }
//                                         }
//
//                                     }
//
//
//                                     continue;
//                                 }
//                             };
//
//
//                         }
//                         FormingRequestResult::ReadMore => {
//                             #[cfg(feature = "debugging")]
//                             {
//                                 tracing::info!("incoming request is not enough: now we need to read more ");
//                             }
//                             continue 'main_loop;
//                         }
//                         FormingRequestResult::Err(_e) => {
//
//                             #[cfg(feature = "debugging")]
//                             {
//                                 tracing::error!("incoming request has error {:?} \n the request is {:?}",_e,
//                                     String::from_utf8_lossy(reading_buffer.chunk())
//                                   );
//                             }
//                             break 'main_loop
//                         }
//                     }
//                 }
//
//                 if   !response_buffer.is_empty() {
//                     if  handle_responding(&mut response_buffer,stream).await.is_err() {
//                         break 'main_loop;
//                     }
//                 }
//                 continue 'main_loop;
//             }
//         }
//         PooledWaterBuffer::recycle(each_request_body_reading_buffer.buffer,BufType::Body);
//         PooledWaterBuffer::recycle(reading_buffer,BufType::Read);
//         PooledWaterBuffer::recycle(response_buffer,BufType::Write);
//     }
//
//
//
//     #[cfg(feature = "use_io_uring")]
//     {
//
//         let mut each_request_body_reading_buffer =
//             BodyReadingBuffer::new(er);
//         let mut reading_buffer = rb;
//         let  response_buffer = wb;
//
//         'main_loop: loop {
//             reserve_buf(&mut reading_buffer);
//
//             if let Ok(read_size)
//                 = match stream {
//                 #[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
//                 HttpStream::AsyncSecure(s) => {
//
//                     let (r,b) = s.read(unsafe{reading_buffer.unsafe_clone()}).await;
//                     r
//                 }
//                 HttpStream::Async(s) => {
//                     let (r,_) = s.read(unsafe{reading_buffer.unsafe_clone()}).await;
//                     r
//                 }
//             }
//             {
//                 // when connection is closed
//                 if read_size == 0 {
//                     break 'main_loop;
//                 }
//                 loop {
//                     let buf_bytes = reading_buffer.chunk();
//                     // each_request_body_reading_buffer.clear();
//                     #[cfg(feature = "debugging")]
//                     {
//                         tracing::info!("the new red data is {}",String::from_utf8_lossy(buf_bytes))
//                     }
//
//                     if buf_bytes.is_empty() {
//
//                         break;
//                     }
//                     use crate::{http::request::{IncomingRequest,FormingRequestResult},server::Http1Context};
//                     #[cfg(feature = "count_connection_parsing_speed")]
//                         let t1 = std::time::SystemTime::now();
//                     let request =
//                         IncomingRequest::<HS,QS>::new(buf_bytes);
//                     #[cfg(feature = "count_connection_parsing_speed")]
//                     {
//                         let t2 = std::time::SystemTime::now();
//                         let dif = t2.duration_since(t1);
//                         println!("request from {:?}  parsed in  {:?}",peer,dif);
//
//                     }
//
//
//                     match request {
//                         FormingRequestResult::Success(request) => {
//
//                             #[cfg(feature = "debugging")]
//                             {
//                                 debug!("new request has been received ");
//                             }
//
//                             let total_request_size = request.get_total_headers_length();
//
//                             if let Some(cl) = request.content_length() {
//                                 let config = get_server_config().max_request_size;
//                                 if *cl +  total_request_size >  config {
//                                     let response = b"HTTP/1.1 413 Payload Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
//                                     let _ = match stream {
//                                         HttpStream::Async(io_stream) => io_stream.write_all(response.as_slice()).await,
//                                     };
//                                     break 'main_loop;
//                                 }
//                             }
//                             let left_bytes = &buf_bytes[total_request_size..];
//
//                             #[cfg(feature = "debugging")]
//                             debug!("left bytes {:?}",String::from_utf8_lossy(left_bytes));
//
//
//                             let mut context =
//                                 HttpContext::new(
//                                     Protocol::from_http1_context(
//                                         Http1Context::new(
//                                             stream,
//                                             unsafe{response_buffer.unsafe_clone()},
//                                             &mut each_request_body_reading_buffer,
//                                             left_bytes,
//                                             request
//                                         )
//                                     ),
//                                     peer
//                                 );
//
//
//                             #[cfg(feature = "thread_shared_struct")]
//                             {
//                                 context.thread_shared_struct = Some(shared_factory.clone());
//                             }
//
//                             #[cfg( feature = "count_connection_parsing_speed")]
//                                 let t1 = std::time::SystemTime::now();
//
//                             _= match  context.serve_ef(matcher.clone()).await {
//
//                                 ServingRequestResults::Stop => {break 'main_loop}
//
//                                 ServingRequestResults::Done => {
//
//                                     #[cfg( feature = "count_connection_parsing_speed")]
//                                     {
//                                         let end = std::time::SystemTime::now();
//                                         println!("request from {:?}  served in {:?}",
//                                                  peer,
//                                                  end.duration_since(t1)
//                                         );
//                                     }
//
//                                     #[cfg(not(feature = "never_close_connections"))]
//                                     {
//
//
//                                         let connection = context.get_from_headers("Connection").unwrap_or(
//                                             Cow::Borrowed("")
//                                         );
//
//                                         #[cfg(not(feature = "close_if_not_keep_alive"))]
//                                         {
//                                             if crate::server::connection::contains_ignore_ascii_case(connection.as_ref(), "Close") {
//                                                 if !response_buffer.is_empty() {
//
//                                                     _= handle_responding(
//                                                         unsafe{response_buffer.unsafe_clone()},
//                                                         stream).await;
//                                                 }
//                                                 break 'main_loop;
//                                             }
//                                         }
//
//                                         #[cfg(feature = "close_if_not_keep_alive")]
//                                         {
//                                             if !contains_ignore_ascii_case(connection.as_ref(),"Keep-Alive") {
//                                                 if !response_buffer.is_empty() {
//                                                     _= crate::server::connection::handle_responding(
//                                                         unsafe{response_buffer.unsafe_clone()},
//                                                         stream).await;                                                  }
//                                                 break 'main_loop;
//                                             }
//                                         }
//                                     }
//
//                                     let content_length = context.content_length();
//                                     match content_length {
//                                         None => {
//                                             if reading_buffer.is_empty() {
//                                                 reading_buffer.reset();
//                                                 break
//                                             }
//                                             #[cfg(feature = "accept_transfer_chunked")]
//                                             {
//                                                 if let Some(h) = context.get_from_headers("Transfer-Encoding"){
//
//
//                                                     if h.contains("chunked") {
//                                                         drop(h);
//                                                         #[cfg(feature = "debugging")]
//                                                         {
//                                                             debug!("request completed by chunked");
//                                                         }
//                                                         reading_buffer.clear();
//                                                         each_request_body_reading_buffer.clear();
//                                                         continue;
//                                                     }
//                                                 }
//
//                                             }
//                                             reading_buffer.advance(total_request_size);
//                                             continue
//                                         }
//                                         Some(content_length) => {
//                                             let content_length = *content_length;
//                                             reading_buffer.advance(total_request_size);
//                                             let mut rem = content_length;
//                                             if rem == 0 { continue }
//                                             // advancing reading buffer length if there is remaining
//                                             let read_buff_len = reading_buffer.len();
//                                             #[cfg(feature = "debugging")]
//                                             {
//                                                 tracing::info!("\
//                                                   \
//                                                   \
//                                                   consumed {}  advanced bytes : {} remaining after serving request with content length {} while reading\
//                                                    buffer is {} while extended bytes is {}"
//                                                       ,
//                                                       each_request_body_reading_buffer.bytes_red_by_buffer,
//                                                       each_request_body_reading_buffer.advanced_bytes,
//                                                     rem,
//                                                       read_buff_len,
//                                                       each_request_body_reading_buffer.extended_bytes,
//                                                   );
//                                             }
//
//
//                                             if read_buff_len > 0 {
//                                                 let td = rem.min(read_buff_len);
//                                                 rem -= td;
//                                                 reading_buffer.advance(td);
//                                                 if rem == 0 {
//                                                     each_request_body_reading_buffer.clear();
//                                                     continue
//                                                 }
//                                             }
//
//                                             #[cfg(feature = "debugging")]
//                                             {
//                                                 debug!("start advancing extended bytes which is {}",each_request_body_reading_buffer.extended_bytes);
//                                             }
//
//                                             while each_request_body_reading_buffer.extended_bytes > 0 {
//                                                 if each_request_body_reading_buffer.advanced_bytes > 0 {
//                                                     let td = each_request_body_reading_buffer.extended_bytes.min(
//                                                         each_request_body_reading_buffer.advanced_bytes
//                                                     );
//                                                     each_request_body_reading_buffer.extended_bytes -= td;
//                                                     each_request_body_reading_buffer.advanced_bytes -= td;
//                                                     continue
//                                                 }
//                                                 each_request_body_reading_buffer
//                                                     .advance(each_request_body_reading_buffer.extended_bytes);
//                                                 each_request_body_reading_buffer.advanced_bytes -=  each_request_body_reading_buffer.extended_bytes;
//                                                 each_request_body_reading_buffer.extended_bytes = 0;
//                                                 break
//                                             }
//
//                                             #[cfg(feature = "debugging")]
//                                             {
//                                                 debug!("end advancing extended bytes ! ");
//                                                 tracing::info!("\
//                                                   \
//                                                   \
//                                                   consumed {}  advanced bytes : {} remaining after serving request with content length {} while reading \
//                                                    buffer is {} while extended bytes is {} while body buffer len is {}"
//                                                       ,
//                                                       each_request_body_reading_buffer.bytes_red_by_buffer,
//                                                       each_request_body_reading_buffer.advanced_bytes,
//                                                       rem,
//                                                       reading_buffer.len(),
//                                                       each_request_body_reading_buffer.extended_bytes,
//                                                       each_request_body_reading_buffer.len(),
//                                                   );
//                                             }
//
//                                             if each_request_body_reading_buffer.advanced_bytes > 0 {
//                                                 let t = each_request_body_reading_buffer.advanced_bytes.min(rem);
//                                                 rem-=t;
//                                             }
//                                             if rem == 0 {
//                                                 reading_buffer.extend_from_slice(each_request_body_reading_buffer.chunk());
//                                                 each_request_body_reading_buffer.clear();
//                                                 continue
//                                             }
//                                             if each_request_body_reading_buffer.len() >  0 {
//                                                 let l = rem.min(each_request_body_reading_buffer.len());
//                                                 rem-=l;
//                                                 each_request_body_reading_buffer.advance(l);
//                                                 if rem == 0 {
//                                                     if each_request_body_reading_buffer.len() > 0 {
//                                                         reading_buffer.extend_from_slice(each_request_body_reading_buffer.chunk());
//                                                     }
//                                                     each_request_body_reading_buffer.clear();
//                                                     continue
//                                                 }
//                                             }
//                                             each_request_body_reading_buffer.clear();
//                                             #[cfg(feature = "debugging")]
//                                             {
//                                                 debug!("start draining remaining content length while rem is {rem}");
//                                             }
//                                             while rem > 0 {
//
//                                                 let r = match stream {
//                                                     #[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
//                                                     HttpStream::AsyncSecure(s) => {
//                                                         let (r,_) = s.read(unsafe{reading_buffer.unsafe_clone()}).await ;
//                                                         r
//                                                     }
//                                                     HttpStream::Async(s) => {
//                                                         let (r,_) = s.read(unsafe{reading_buffer.unsafe_clone()}).await ;
//                                                         r
//                                                     }
//                                                 };
//                                                 if let Ok( r) = r {
//                                                     let l = r.min(rem);
//                                                     rem -= l;
//                                                     reading_buffer.advance(l);
//                                                 } else {  break 'main_loop; }
//                                             }
//                                             #[cfg(feature = "debugging")]
//                                             {
//                                                 debug!("[end] draining remaining content length");
//                                             }
//                                         }
//
//                                     }
//
//
//                                     continue;
//                                 }
//                             };
//
//
//                         }
//                         FormingRequestResult::ReadMore => {
//                             #[cfg(feature = "debugging")]
//                             {
//                                 tracing::info!("incoming request is not enough: now we need to read more ");
//                             }
//                             continue 'main_loop;
//                         }
//                         FormingRequestResult::Err(_e) => {
//                             #[cfg(feature = "debugging")]
//                             {
//                                 tracing::error!("incoming request has error {:?} \n the request is {:?}",_e,
//                                     String::from_utf8_lossy(reading_buffer.chunk())
//                                   );
//                             }
//                             break 'main_loop;
//
//                         }
//                     }
//                 }
//                 if !response_buffer.is_empty() {
//                     if  handle_responding(unsafe{response_buffer.unsafe_clone()},stream).await.is_err() {
//                         break 'main_loop;
//                     }
//                 }
//                 continue 'main_loop;
//             }
//             else {
//                 break 'main_loop;
//             }
//         }
//
//         if !response_buffer.is_empty() {
//             _= handle_responding(unsafe{response_buffer.unsafe_clone()},stream).await;
//         }
//
//         PooledWaterBuffer::recycle(each_request_body_reading_buffer.buffer,BufType::Body);
//         PooledWaterBuffer::recycle(reading_buffer,BufType::Read);
//         PooledWaterBuffer::recycle(response_buffer,BufType::Write);
//     }
//
//
// }


#[cfg(feature = "use_io_uring")]
use std::borrow::Cow;
use std::net::SocketAddr;
use std::ops::Deref;
use bytes::{Buf};
use  water_buffer::WaterBuffer as BM; type BytesMut = BM<u8>;
#[cfg(not(feature = "use_io_uring"))]
use tokio::io::{AsyncWrite,AsyncRead,AsyncReadExt,AsyncWriteExt};


#[cfg(not(feature = "use_io_uring"))]
use tokio::net::TcpStream;
#[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
use tokio_rustls::server::TlsStream;
// #[cfg(feature = "use_io_uring")]
// use tokio_uring::BufResult;


#[cfg(feature = "debugging")]
use tracing::{debug};
#[cfg(not(feature = "use_io_uring"))]
use crate::http::request::{FormingRequestResult, IncomingRequest};
use crate::server::{get_server_config, CapsuleWaterController, HttpContext, HttpStream, Protocol, ServingRequestResults};
#[cfg(not(feature = "use_io_uring"))]
use crate::server::Http1Context;

use crate::server::matcher::Matcher;
#[cfg(all(not(feature = "use_only_http1"),not(feature = "use_io_uring")))]
use crate::server::sr_context::{Http2Context};
#[cfg(feature = "use_io_uring")]
use crate::util::contains_ignore_ascii_case;

pub enum WaterStream {
    #[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
    TLS(Box<TlsStream<TcpStream>>),

    #[cfg(feature = "use_io_uring")]
    TOStream(tokio_uring::net::TcpStream),
    #[cfg(not(feature = "use_io_uring"))]
    TOStream(TcpStream)
}
pub (crate) struct ConnectionStream {
    io:WaterStream,
    address:SocketAddr
}



impl  ConnectionStream {

    pub (crate) fn new(io:WaterStream,address:SocketAddr)->Self{
        Self {
            io,
            address
        }
    }

    #[inline(always)]
    pub (crate) async fn serve<
        #[cfg(feature = "use_tokio_send")]
        Holder:Send + 'static,
        #[cfg(not(feature = "use_tokio_send"))]
        Holder,
        #[cfg(all(feature = "thread_shared_struct",not(feature = "use_tokio_send")))]
        SHARED:Clone,
        #[cfg(all(feature = "thread_shared_struct",feature = "use_tokio_send"))]
        SHARED:Clone + Send + 'static,
        const HS:usize,const QS:usize,>
    (self,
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
        #[cfg(feature = "debugging")]
        {
             debug!("new connection from  : {:?}",self.address);
        }


        match  self.io {
            #[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
            WaterStream::TLS( stream) => {
                #[cfg(feature = "debugging")]
                {
                    debug!("{:?} connected by tls layer",self.address);
                }
                #[cfg(all(not(feature = "use_only_http1"),not(feature = "use_io_uring")))]
                if let Some(alpn_preface) = stream.get_ref().1.alpn_protocol() {
                    {

                        if alpn_preface == b"h2" {

                            let handshake
                                = h2::server::handshake(stream).await;
                            if let Ok(mut connection) = handshake {
                                let  original_buffer = BytesMut::with_capacity(
                                    crate::server::EACH_REQUEST_BODY_READING_BUFFER
                                );
                                let mut reading_buffer =
                                    BodyReadingBuffer::new(original_buffer);

                                while let Some(
                                    Ok(batch))
                                    = connection.accept().await {
                                    #[cfg(feature = "thread_shared_struct")]
                                    let mut context:HttpContext<Holder,SHARED,HS,QS> =
                                        HttpContext::new(
                                            Protocol::<'_,HS, QS>::from_http2_context(
                                                Http2Context
                                                    ::<'_>
                                                ::new(batch, &mut reading_buffer)
                                            ),
                                            &self.address
                                        );

                                    #[cfg(not(feature = "thread_shared_struct"))]
                                        let mut context:HttpContext<Holder,HS,QS> =
                                        HttpContext::new(
                                            Protocol::<'_,HS, QS>::from_http2_context(
                                                Http2Context
                                                    ::<'_>
                                                ::new(batch, &mut reading_buffer)
                                            ),
                                            &self.address
                                        );

                                    let matcher = matcher.clone();
                                    match  context.serve_ef(matcher).await {
                                        ServingRequestResults::Stop => {
                                            return;
                                        }
                                        ServingRequestResults::Done => {
                                            continue;
                                        }
                                    };
                                }
                            }
                            return;
                        }
                    }
                }
                #[cfg(feature = "thread_shared_struct")]
                Self::handle_h1_connections(
                    HttpStream::AsyncSecure(stream)
                    ,&self.address,
                    controller,
                    shared_factory,
                    matcher
                ).await;
                #[cfg(not(feature = "thread_shared_struct"))]
                Self::handle_h1_connections(
                    HttpStream::AsyncSecure(stream)
                    ,&self.address,
                    controller,
                    matcher.clone()
                ).await;

            }
            WaterStream::TOStream(stream) => {

                #[cfg(feature = "debugging")]
                {
                    debug!("{:?} connected without secure layer (tls)",self.address);
                }

                #[cfg(not(feature = "use_only_http1"))]
                #[cfg(all(not(feature = "use_io_uring")))]
                {
                    let mut preface :[u8;3]=[0;3];
                    _=stream.peek(&mut preface).await;
                    if preface == *b"PRI" {

                        #[cfg(feature = "debugging")]
                        {
                            debug!("{:?} connection is using http2 protocol",self.address);
                        }
                        if let Ok(mut connection) =  h2::server::handshake(stream).await {
                            while let Some(Ok(batch)) = connection.accept().await {
                                let mut reading_buffer =
                                    BodyReadingBuffer::new(BytesMut::with_capacity(crate::server::configurations::EACH_REQUEST_BODY_READING_BUFFER));
                                #[cfg(feature = "thread_shared_struct")]
                                    let mut context =
                                    HttpContext::<'_,Holder,SHARED,HS,QS>::new(
                                        Protocol::<'_,HS, QS>::from_http2_context(
                                            Http2Context
                                                ::<>
                                            ::new(
                                                batch,
                                                &mut reading_buffer
                                            )
                                        ),
                                        &self.address
                                    );
                                #[cfg(feature = "thread_shared_struct")]
                                {
                                    context.thread_shared_struct = Some(shared_factory.clone());
                                }


                                #[cfg(not(feature = "thread_shared_struct"))]
                                    let mut context =
                                    HttpContext::new(
                                        Protocol::<'_,HS, QS>::from_http2_context(
                                            Http2Context
                                                ::<>
                                            ::new(
                                                batch,
                                                &mut reading_buffer
                                            )
                                        ),
                                        &self.address
                                    );
                                match  context.serve_ef(matcher.clone()).await {
                                    ServingRequestResults::Stop => {break;}
                                    ServingRequestResults::Done => {
                                        continue;
                                    }
                                };
                            }
                        }
                        return;
                    }
                }


                #[cfg(feature = "debugging")]
                {
                    debug!("{:?} connection is using http1 protocol",self.address);
                }

                #[cfg(feature = "thread_shared_struct")]
                Self::handle_h1_connections(
                    HttpStream::Async(stream),&self.address,controller,shared_factory,matcher).await;
                #[cfg(not(feature = "thread_shared_struct"))]
                Self::handle_h1_connections(
                    HttpStream::Async(stream),&self.address,controller,matcher).await;
            }
        };

        #[cfg(feature = "debugging")]
        {
            debug!("connection {:?} has been closed",self.address);
        }
    }







    // Tokio (non io_uring) version. Place inside `impl ConnectionStream`.
    // #[cfg(not(feature = "use_io_uring"))]
    // #[inline]
    // async fn handle_h1_connections<
    //     #[cfg(feature = "use_tokio_send")]
    //     Holder: Send + 'static,
    //     #[cfg(not(feature = "use_tokio_send"))]
    //     Holder,
    //     #[cfg(all(feature = "thread_shared_struct", not(feature = "use_tokio_send")))]
    //     SHARED: Clone,
    //     #[cfg(all(feature = "thread_shared_struct", feature = "use_tokio_send"))]
    //     SHARED: Clone + Send + 'static,
    //     const HS: usize,
    //     const QS: usize,
    // >(
    //     mut stream: HttpStream,
    //     peer: &SocketAddr,
    //     #[cfg(feature = "thread_shared_struct")]
    //     _controller: &'static CapsuleWaterController<Holder, SHARED, HS, QS>,
    //     #[cfg(not(feature = "thread_shared_struct"))]
    //     _controller: &'static CapsuleWaterController<Holder, HS, QS>,
    //     #[cfg(feature = "thread_shared_struct")]
    //     shared_factory: SHARED,
    //     #[cfg(feature = "thread_shared_struct")]
    //     matcher: Matcher<Holder, SHARED, HS, QS>,
    //     #[cfg(not(feature = "thread_shared_struct"))]
    //     matcher: Matcher<Holder, HS, QS>,
    // )
    // {
    //     use crate::server::io::buf::{PooledBufferType as BufType, PooledWaterBuffer};
    //     use futures::FutureExt;
    //     use std::pin::Pin;
    //     use std::task::Poll;
    //
    //     let max_request_size = get_server_config().max_request_size;
    //     let mut body = BodyReadingBuffer::empty();
    //     let mut reading_buffer_opt: Option<BytesMut> = None;
    //     let mut response_buffer_opt: Option<BytesMut> = None;
    //     #[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send")))]
    //         let mut hot_guard = HotConnGuard::new();
    //
    //     'main_loop: loop {
    //         #[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send")))]
    //             let mut offload_now = false;
    //
    //         let read_size: usize = match &mut stream {
    //             // Plaintext with nothing buffered: hold no buffers while idle.
    //             HttpStream::Async(s) if reading_buffer_opt.as_ref().is_none_or(|b| b.is_empty()) => {
    //                 // Responses are already flushed on every path that reaches here.
    //                 if let Some(wb) = response_buffer_opt.take() {
    //                     PooledWaterBuffer::recycle(wb, BufType::Write);
    //                 }
    //                 if let Some(rb) = reading_buffer_opt.take() {
    //                     PooledWaterBuffer::recycle(rb, BufType::Read);
    //                 }
    //
    //                 #[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send")))]
    //                     let may_offload = hot_guard.should_offload()
    //                     && crate::server::local_dist::has_idle_worker(hot_guard.worker_id);
    //                 #[cfg(not(all(feature = "distribute_over_local", not(feature = "use_tokio_send"))))]
    //                     let may_offload = false;
    //
    //                 // poll_read (not try_read): after a short read Tokio can wait
    //                 // for the next event without an extra recv.
    //                 let result = std::future::poll_fn(|cx| {
    //                     let mut rb = PooledWaterBuffer::new(BufType::Read).take_inner();
    //                     rb.reset();
    //                     let (poll, n) = {
    //                         let mut dst = tokio::io::ReadBuf::new(rb.chunk_mut());
    //                         let poll = Pin::new(&mut *s).poll_read(cx, &mut dst);
    //                         (poll, dst.filled().len())
    //                     };
    //                     match poll {
    //                         Poll::Ready(Ok(())) => Poll::Ready(Ok(Some((n, rb)))),
    //                         Poll::Ready(Err(e)) => {
    //                             PooledWaterBuffer::recycle(rb, BufType::Read);
    //                             Poll::Ready(Err(e))
    //                         }
    //                         Poll::Pending => {
    //                             PooledWaterBuffer::recycle(rb, BufType::Read);
    //                             if may_offload {
    //                                 Poll::Ready(Ok(None))
    //                             } else {
    //                                 Poll::Pending
    //                             }
    //                         }
    //                     }
    //                 })
    //                     .await;
    //
    //                 match result {
    //                     Ok(Some((n, rb))) => {
    //                         reading_buffer_opt = Some(rb);
    //                         n
    //                     }
    //                     Ok(None) => {
    //                         #[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send")))]
    //                         {
    //                             offload_now = true;
    //                         }
    //                         0
    //                     }
    //                     Err(_) => break 'main_loop,
    //                 }
    //             }
    //             // TLS, or a partially received request.
    //             _ => {
    //                 let rb = reading_buffer_opt
    //                     .get_or_insert_with(|| PooledWaterBuffer::new(BufType::Read).take_inner());
    //                 reserve_buf(rb);
    //                 match stream.poll_read(rb).now_or_never() {
    //                     Some(Ok(n)) => n,
    //                     Some(Err(_)) => break 'main_loop,
    //                     None => {
    //                         if let Some(wb) = response_buffer_opt.as_mut() {
    //                             if !wb.is_empty() && handle_responding(wb, &mut stream).await.is_err() {
    //                                 break 'main_loop;
    //                             }
    //                         }
    //                         match stream.read(rb).await {
    //                             Ok(n) => n,
    //                             Err(_) => break 'main_loop,
    //                         }
    //                     }
    //                 }
    //             }
    //         };
    //
    //         #[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send")))]
    //         if offload_now {
    //             let owned = match stream {
    //                 HttpStream::Async(t) => t,
    //                 #[cfg(feature = "support_tls")]
    //                 _ => unreachable!(),
    //             };
    //             let Ok(std_tcp) = owned.into_std() else { return };
    //             match crate::server::local_dist::try_offload(hot_guard.worker_id, std_tcp, *peer) {
    //                 Ok(()) => return,
    //                 Err(std_tcp) => match TcpStream::from_std(std_tcp) {
    //                     Ok(t) => {
    //                         // Wait here so a failed offload cannot spin.
    //                         if t.readable().await.is_err() {
    //                             return;
    //                         }
    //                         stream = HttpStream::Async(t);
    //                     }
    //                     Err(_) => return,
    //                 },
    //             }
    //             continue 'main_loop;
    //         }
    //
    //         if read_size == 0 {
    //             if let Some(wb) = response_buffer_opt.as_mut() {
    //                 if !wb.is_empty() {
    //                     let _ = handle_responding(wb, &mut stream).await;
    //                 }
    //             }
    //             break 'main_loop;
    //         }
    //
    //         let reading_buffer = reading_buffer_opt
    //             .get_or_insert_with(|| PooledWaterBuffer::new(BufType::Read).take_inner());
    //         let response_buffer = response_buffer_opt
    //             .get_or_insert_with(|| PooledWaterBuffer::new(BufType::Write).take_inner());
    //         reading_buffer.advance_mut(read_size);
    //
    //         // Serve every complete request already buffered (pipelining).
    //         while !reading_buffer.is_empty() {
    //             if response_buffer.len() >= 16 * 1024
    //                 && handle_responding(response_buffer, &mut stream).await.is_err()
    //             {
    //                 break 'main_loop;
    //             }
    //
    //             let buf_bytes = reading_buffer.chunk();
    //             let request = match IncomingRequest::<HS, QS>::new(buf_bytes) {
    //                 FormingRequestResult::Success(request) => request,
    //                 FormingRequestResult::ReadMore => {
    //                     if reading_buffer.len() > 64 * 1024 {
    //                         response_buffer.extend_from_slice(b"HTTP/1.1 431 Request Header Fields Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    //                         flush_and_shutdown_write(response_buffer, &mut stream).await;
    //                         break 'main_loop;
    //                     }
    //                     continue 'main_loop;
    //                 }
    //                 FormingRequestResult::Err(_) => {
    //                     response_buffer.extend_from_slice(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    //                     flush_and_shutdown_write(response_buffer, &mut stream).await;
    //                     break 'main_loop;
    //                 }
    //             };
    //
    //             let header_len = request.get_total_headers_length();
    //             let declared = request.content_length().map(|cl| *cl);
    //
    //             if declared.is_some_and(|cl| cl.saturating_add(header_len) > max_request_size) {
    //                 response_buffer.extend_from_slice(b"HTTP/1.1 413 Payload Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    //                 flush_and_shutdown_write(response_buffer, &mut stream).await;
    //                 break 'main_loop;
    //             }
    //             if !request.headers().has_host {
    //                 response_buffer.extend_from_slice(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    //                 flush_and_shutdown_write(response_buffer, &mut stream).await;
    //                 break 'main_loop;
    //             }
    //
    //             let left_bytes = &buf_bytes[header_len..];
    //             if declared.is_some_and(|cl| left_bytes.len() < cl)
    //                 && request
    //                 .headers()
    //                 .get_as_bytes("Expect")
    //                 .is_some_and(|v| v.eq_ignore_ascii_case(b"100-continue"))
    //             {
    //                 response_buffer.extend_from_slice(b"HTTP/1.1 100 Continue\r\n\r\n");
    //                 if handle_responding(response_buffer, &mut stream).await.is_err() {
    //                     break 'main_loop;
    //                 }
    //             }
    //
    //             // Scope the context so its borrows end before the buffers are touched.
    //             let (close, content_length) = {
    //                 #[cfg(feature = "thread_shared_struct")]
    //                     let mut context = HttpContext::<Holder, SHARED, HS, QS>::new(
    //                     Protocol::Http1(Http1Context::new(
    //                         &mut stream, response_buffer, &mut body, left_bytes, request,
    //                     )),
    //                     peer,
    //                 );
    //                 #[cfg(not(feature = "thread_shared_struct"))]
    //                     let mut context = HttpContext::<Holder, HS, QS>::new(
    //                     Protocol::Http1(Http1Context::new(
    //                         &mut stream, response_buffer, &mut body, left_bytes, request,
    //                     )),
    //                     peer,
    //                 );
    //                 #[cfg(feature = "thread_shared_struct")]
    //                 {
    //                     context.thread_shared_struct = Some(shared_factory.clone());
    //                 }
    //
    //                 if let ServingRequestResults::Stop = context.serve_ef(matcher.clone()).await {
    //                     break 'main_loop;
    //                 }
    //
    //                 #[allow(unused)]
    //                  let mut close = false;
    //                 #[cfg(not(feature = "never_close_connections"))]
    //                 {
    //                     let value = context.get_from_headers_as_bytes("Connection").unwrap_or(&[]);
    //                     #[cfg(not(feature = "close_if_not_keep_alive"))]
    //                     {
    //                         close = bytes_contains_ignore_ascii_case(value, b"close");
    //                     }
    //                     #[cfg(feature = "close_if_not_keep_alive")]
    //                     {
    //                         close = !bytes_contains_ignore_ascii_case(value, b"keep-alive");
    //                     }
    //                 }
    //                 // We cannot know where an unread chunked body ends: never reuse
    //                 // the connection, or leftover bytes could be parsed as a request.
    //                 if context.get_from_headers_as_bytes("Transfer-Encoding").is_some() {
    //                     close = true;
    //                 }
    //                 (close, context.content_length().map(|cl| *cl))
    //             };
    //
    //             #[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send")))]
    //             hot_guard.record_request();
    //
    //             if close {
    //                 flush_and_shutdown_write(response_buffer, &mut stream).await;
    //                 break 'main_loop;
    //             }
    //
    //             reading_buffer.advance(header_len);
    //
    //             let mut rem = content_length.unwrap_or(0);
    //             if rem == 0 {
    //                 body.clear();
    //                 continue;
    //             }
    //
    //             // 1. Body bytes that arrived with the headers.
    //             let buffered = rem.min(reading_buffer.len());
    //             reading_buffer.advance(buffered);
    //             rem -= buffered;
    //
    //             // 2. Body bytes the handler already read into `body`.
    //             if rem > 0 {
    //                 // `extended` is a copy of bytes counted in step 1.
    //                 let extended = body.extended_bytes;
    //                 let advanced = body.advanced_bytes;
    //                 let copied_left = extended.saturating_sub(advanced).min(body.len());
    //                 body.advance(copied_left);
    //
    //                 rem -= advanced.saturating_sub(extended).min(rem);
    //                 let take = rem.min(body.len());
    //                 body.advance(take);
    //                 rem -= take;
    //
    //                 // Anything past this body belongs to the next request.
    //                 if rem == 0 && !body.is_empty() {
    //                     reading_buffer.reset();
    //                     reading_buffer.extend_from_slice(body.chunk());
    //                 }
    //             }
    //             body.clear();
    //
    //             // 3. Drain what is still on the socket.
    //             while rem > 0 {
    //                 if reading_buffer.is_empty() {
    //                     reading_buffer.reset();
    //                 }
    //                 reserve_buf(reading_buffer);
    //                 let n = match stream.read(reading_buffer).await {
    //                     Ok(0) | Err(_) => break 'main_loop,
    //                     Ok(n) => n,
    //                 };
    //                 reading_buffer.advance_mut(n);
    //                 let used = n.min(rem);
    //                 reading_buffer.advance(used);
    //                 rem -= used;
    //             }
    //         }
    //
    //         // One write for all responses produced by this read.
    //         if !response_buffer.is_empty()
    //             && handle_responding(response_buffer, &mut stream).await.is_err()
    //         {
    //             break 'main_loop;
    //         }
    //     }
    //
    //     body.clear();
    //     if let Some(rb) = reading_buffer_opt.take() {
    //         PooledWaterBuffer::recycle(rb, BufType::Read);
    //     }
    //     if let Some(wb) = response_buffer_opt.take() {
    //         PooledWaterBuffer::recycle(wb, BufType::Write);
    //     }
    // }





    #[inline(always)]
    async fn handle_h1_connections
    <
        #[cfg(feature = "use_tokio_send")]
        Holder:Send + 'static,
        #[cfg(not(feature = "use_tokio_send"))]
        Holder,
        #[cfg(all(feature = "thread_shared_struct",not(feature = "use_tokio_send")))]
        SHARED:Clone,
        #[cfg(all(feature = "thread_shared_struct",feature = "use_tokio_send"))]
        SHARED:Clone + Send + 'static,
        const HS:usize,
        const QS:usize,>
    (mut stream:HttpStream,peer:&SocketAddr,
     #[cfg(feature = "thread_shared_struct")]
     _controller:&'static  CapsuleWaterController<Holder,SHARED,HS,QS>,
     #[cfg(not(feature = "thread_shared_struct"))]
     _controller:&'static  CapsuleWaterController<Holder,HS,QS>,
     #[cfg(feature = "thread_shared_struct")]
     shared_factory:SHARED,
     #[cfg(feature = "thread_shared_struct")]
     matcher:Matcher<Holder,SHARED,HS,QS>,
     #[cfg(not(feature = "thread_shared_struct"))]
     matcher:Matcher<Holder,HS,QS>
    )
    {
        use crate::server::io::buf::{PooledWaterBuffer,PooledBufferType as BufType};
        #[cfg(feature = "use_io_uring")]
            let mut er_pool = PooledWaterBuffer::new(BufType::Body);
        #[cfg(feature = "use_io_uring")]
            let er  = er_pool.take_inner();
        #[cfg(feature = "use_io_uring")]
            let mut rb_pool = PooledWaterBuffer::new(BufType::Read);
        #[cfg(feature = "use_io_uring")]
            let mut wb_pool = PooledWaterBuffer::new(BufType::Write);
        #[cfg(feature = "use_io_uring")]
            let rb  = rb_pool.take_inner();
        #[cfg(feature = "use_io_uring")]
            let wb  = wb_pool.take_inner();

        #[cfg(not(feature = "use_io_uring"))]
        {
            use futures::FutureExt;

            let mut each_request_body_reading_buffer = BodyReadingBuffer::empty();
            let mut reading_buffer_opt: Option<BytesMut> = None;
            let mut response_buffer_opt: Option<BytesMut> = None;
            #[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send")))]
                let mut hot_guard = HotConnGuard::new();

            'main_loop: loop {
                // Idle plaintext connections return their buffers to the
                // thread-local pool while parked in `readable().await`.
                #[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send")))]
                    let mut offload_now = false;
                let read_size: usize = match &mut stream {
                    HttpStream::Async(s) if reading_buffer_opt.as_ref().is_none_or(|b| b.is_empty()) => {
                        let mut rb = reading_buffer_opt
                            .take()
                            .unwrap_or_else(|| PooledWaterBuffer::new(BufType::Read).take_inner());
                        rb.reset();
                        loop {
                            // CHANGED: poll_read instead of try_read. After a short read
                            // Tokio already knows the socket is drained, so no extra recv.
                            let read = tokio::task::unconstrained(std::future::poll_fn(|cx| {
                                use std::task::Poll;
                                let mut dst = tokio::io::ReadBuf::new(rb.chunk_mut());
                                match std::pin::Pin::new(&mut *s).poll_read(cx, &mut dst) {
                                    Poll::Ready(Ok(())) => Poll::Ready(Ok(dst.filled().len())),
                                    Poll::Ready(Err(e)) => Poll::Ready(Err(e)),
                                    Poll::Pending => Poll::Ready(Err(std::io::ErrorKind::WouldBlock.into())),
                                }
                            }))
                                .await;

                            match read {
                                Ok(n) => {
                                    reading_buffer_opt = Some(rb);
                                    break n;
                                }
                                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                                    // Flush, then recycle both buffers while parked idle.
                                    PooledWaterBuffer::recycle(rb, BufType::Read);
                                    if let Some(mut wb) = response_buffer_opt.take() {
                                        if !wb.is_empty() {
                                            if handle_responding(&mut wb, s).await.is_err() {
                                                PooledWaterBuffer::recycle(wb, BufType::Write);
                                                break 'main_loop;
                                            }
                                        }
                                        PooledWaterBuffer::recycle(wb, BufType::Write);
                                    }
                                    #[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send")))]
                                    if hot_guard.should_offload() {
                                        offload_now = true;
                                        break 0;
                                    }
                                    if s.readable().await.is_err() {
                                        break 'main_loop;
                                    }
                                    rb = PooledWaterBuffer::new(BufType::Read).take_inner();
                                    rb.reset();
                                }
                                Err(_) => {
                                    PooledWaterBuffer::recycle(rb, BufType::Read);
                                    break 'main_loop;
                                }
                            }
                        }
                    }
                    _ => {
                        let reading_buffer = reading_buffer_opt
                            .get_or_insert_with(|| PooledWaterBuffer::new(BufType::Read).take_inner());
                        reserve_buf(reading_buffer);
                        match stream.poll_read(reading_buffer).now_or_never() {
                            None => {
                                if let Some(wb) = response_buffer_opt.as_mut() {
                                    if !wb.is_empty() {
                                        if handle_responding_http_stream(wb, &mut stream).await.is_err() {
                                            break 'main_loop;
                                        }
                                    }
                                }
                                match stream.read(reading_buffer).await {
                                    Ok(n) => n,
                                    _ => break 'main_loop,
                                }
                            }
                            Some(Ok(n)) => n,
                            Some(Err(_)) => break 'main_loop,
                        }
                    }
                };

                #[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send")))]
                if offload_now {
                    let owned_tcp = match stream {
                        HttpStream::Async(t) => t,
                        #[cfg(feature = "support_tls")]
                        _ => unreachable!(),
                    };
                    match owned_tcp.into_std() {
                        Ok(std_tcp) => {
                            match crate::server::local_dist::try_offload(hot_guard.worker_id, std_tcp, *peer) {
                                Ok(()) => return,
                                Err(std_tcp) => match TcpStream::from_std(std_tcp) {
                                    Ok(tokio_tcp) => stream = HttpStream::Async(tokio_tcp),
                                    Err(_) => return,
                                },
                            }
                        }
                        Err(_) => return,
                    }
                    let s_re = match &mut stream {
                        HttpStream::Async(t) => t,
                        #[cfg(feature = "support_tls")]
                        _ => unreachable!(),
                    };
                    if s_re.readable().await.is_err() {
                        break 'main_loop;
                    }
                    continue 'main_loop;
                }

                if read_size == 0 {
                    if let Some(wb) = response_buffer_opt.as_mut() {
                        if !wb.is_empty() {
                            _ = handle_responding_http_stream(wb, &mut stream).await;
                        }
                    }
                    break 'main_loop;
                }
                let reading_buffer = reading_buffer_opt
                    .get_or_insert_with(|| PooledWaterBuffer::new(BufType::Read).take_inner());
                let response_buffer = response_buffer_opt
                    .get_or_insert_with(|| PooledWaterBuffer::new(BufType::Write).take_inner());
                {
                    #[cfg(feature = "debugging")]
                    {
                        debug!("new red data is {:?}",String::from_utf8_lossy(reading_buffer.chunk()));
                    }
                    reading_buffer.advance_mut(read_size);

                    let write_flush_threshold = {
                        let conf = get_server_config();
                        conf.max_buffer_size_for_cache_writing_buffers
                            .max(conf.default_write_buffer_size)
                    };
                    loop {
                        if response_buffer.len() >= write_flush_threshold {
                            if handle_responding_http_stream(response_buffer, &mut stream).await.is_err() {
                                break 'main_loop;
                            }
                        }
                        let buf_bytes = reading_buffer.chunk();

                        #[cfg(feature = "debugging")]
                        {
                            tracing::info!("the new red data is {}",String::from_utf8_lossy(buf_bytes))
                        }

                        if buf_bytes.is_empty() { break }
                        #[cfg(feature = "count_connection_parsing_speed")]
                            let t1 = std::time::SystemTime::now();

                        let request = IncomingRequest::<HS,QS>::new(buf_bytes);
                        #[cfg(feature = "count_connection_parsing_speed")]
                        {
                            let t2 = std::time::SystemTime::now();
                            let dif = t2.duration_since(t1);
                            println!("request from {:?}  parsed in  {:?}",peer,dif);
                        }

                        match request {
                            FormingRequestResult::Success(request) => {
                                #[cfg(feature = "debugging")]
                                {
                                    debug!("new request has been received ");
                                }

                                let total_request_size = request.get_total_headers_length();

                                if let Some(cl) = request.content_length() {
                                    let config = get_server_config().max_request_size;
                                    if *cl + total_request_size > config {
                                        let response = b"HTTP/1.1 413 Payload Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                                        response_buffer.extend_from_slice(response);
                                        flush_and_shutdown_write(response_buffer, &mut stream).await;
                                        break 'main_loop;
                                    }
                                }
                                let left_bytes = &buf_bytes[total_request_size..];

                                if !request.headers().has_host {
                                    response_buffer.extend_from_slice(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                                    flush_and_shutdown_write(response_buffer, &mut stream).await;
                                    break 'main_loop;
                                }

                                if let Some(&cl) = request.content_length() {
                                    if left_bytes.len() < cl
                                        && request.headers().get_as_bytes("Expect")
                                        .is_some_and(|v| v.eq_ignore_ascii_case(b"100-continue"))
                                    {
                                        response_buffer.extend_from_slice(b"HTTP/1.1 100 Continue\r\n\r\n");
                                        if handle_responding_http_stream(response_buffer, &mut stream).await.is_err() {
                                            break 'main_loop;
                                        }
                                    }
                                }

                                #[cfg(feature = "debugging")]
                                debug!("left bytes {:?}",String::from_utf8_lossy(left_bytes));

                                #[cfg(feature = "thread_shared_struct")]
                                    let mut context = HttpContext::<Holder,SHARED, HS, QS>::new(
                                    Protocol::Http1(Http1Context::new(
                                        &mut stream,
                                        response_buffer,
                                        &mut each_request_body_reading_buffer,
                                        left_bytes,
                                        request
                                    )),
                                    peer
                                );

                                #[cfg(not(feature = "thread_shared_struct"))]
                                    let mut context = HttpContext::<Holder, HS, QS>::new(
                                    Protocol::Http1(Http1Context::new(
                                        &mut stream,
                                        response_buffer,
                                        &mut each_request_body_reading_buffer,
                                        left_bytes,
                                        request
                                    )),
                                    peer
                                );

                                #[cfg(feature = "thread_shared_struct")]
                                {
                                    context.thread_shared_struct = Some(shared_factory.clone());
                                }

                                #[cfg(feature = "count_connection_parsing_speed")]
                                    let t1 = std::time::SystemTime::now();

                                _= match context.serve_ef(matcher.clone()).await {
                                    ServingRequestResults::Stop => { break 'main_loop; }

                                    ServingRequestResults::Done => {
                                        #[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send")))]
                                        hot_guard.record_request();

                                        #[cfg(feature = "count_connection_parsing_speed")]
                                        {
                                            let end = std::time::SystemTime::now();
                                            println!("request from {:?}  served in {:?}",
                                                     peer,
                                                     end.duration_since(t1)
                                            );
                                        }

                                        #[cfg(not(feature = "never_close_connections"))]
                                        {
                                            let conn_bytes = context.get_from_headers_as_bytes("Connection").unwrap_or(&[]);

                                            #[cfg(not(feature = "close_if_not_keep_alive"))]
                                            {
                                                if bytes_contains_ignore_ascii_case(conn_bytes, b"close") {
                                                    if !response_buffer.is_empty() {
                                                        _= flush_and_shutdown_write(response_buffer,&mut stream).await;
                                                    }
                                                    break 'main_loop;
                                                }
                                            }

                                            #[cfg(feature = "close_if_not_keep_alive")]
                                            {
                                                if !bytes_contains_ignore_ascii_case(conn_bytes, b"keep-alive") {
                                                    if !response_buffer.is_empty() {
                                                        _= handle_responding_http_stream(response_buffer, &mut stream).await;
                                                    }
                                                    break 'main_loop;
                                                }
                                            }
                                        }

                                        let content_length = context.content_length();

                                        match content_length {
                                            None => {
                                                #[cfg(feature = "accept_transfer_chunked")]
                                                if context.is_transfer_chunked() {
                                                    #[cfg(feature = "debugging")]
                                                    {
                                                        debug!("request completed by chunked");
                                                    }
                                                    reading_buffer.clear();
                                                    each_request_body_reading_buffer.clear();
                                                    continue;
                                                }

                                                reading_buffer.advance(total_request_size);
                                                if reading_buffer.is_empty() { reading_buffer.clear(); continue 'main_loop; }
                                                continue;
                                            }
                                            Some(content_length) => {
                                                let content_length = *content_length;
                                                reading_buffer.advance(total_request_size);
                                                let mut rem = content_length;
                                                if rem == 0 { continue }
                                                let read_buff_len = reading_buffer.len();
                                                #[cfg(feature = "debugging")]
                                                {
                                                    tracing::info!("consumed {}  advanced bytes : {} remaining after serving request with content length {} while reading buffer is {} while extended bytes is {}",
                                                        each_request_body_reading_buffer.bytes_red_by_buffer,
                                                        each_request_body_reading_buffer.advanced_bytes,
                                                        rem,
                                                        read_buff_len,
                                                        each_request_body_reading_buffer.extended_bytes,
                                                    );
                                                }

                                                if read_buff_len > 0 {
                                                    let td = rem.min(read_buff_len);
                                                    rem -= td;
                                                    reading_buffer.advance(td);
                                                    if rem == 0 {
                                                        each_request_body_reading_buffer.clear();
                                                        continue
                                                    }
                                                }

                                                #[cfg(feature = "debugging")]
                                                {
                                                    debug!("start advancing extended bytes which is {}",each_request_body_reading_buffer.extended_bytes);
                                                }

                                                while each_request_body_reading_buffer.extended_bytes > 0 {
                                                    if each_request_body_reading_buffer.advanced_bytes > 0 {
                                                        let td = each_request_body_reading_buffer.extended_bytes.min(
                                                            each_request_body_reading_buffer.advanced_bytes
                                                        );
                                                        each_request_body_reading_buffer.extended_bytes -= td;
                                                        each_request_body_reading_buffer.advanced_bytes -= td;
                                                        continue
                                                    }
                                                    each_request_body_reading_buffer
                                                        .advance(each_request_body_reading_buffer.extended_bytes);
                                                    each_request_body_reading_buffer.advanced_bytes -= each_request_body_reading_buffer.extended_bytes;
                                                    each_request_body_reading_buffer.extended_bytes = 0;
                                                    break
                                                }

                                                #[cfg(feature = "debugging")]
                                                {
                                                    debug!("end advancing extended bytes ! ");
                                                    tracing::info!("consumed {}  advanced bytes : {} remaining after serving request with content length {} while reading buffer is {} while extended bytes is {} while body buffer len is {}",
                                                        each_request_body_reading_buffer.bytes_red_by_buffer,
                                                        each_request_body_reading_buffer.advanced_bytes,
                                                        rem,
                                                        reading_buffer.len(),
                                                        each_request_body_reading_buffer.extended_bytes,
                                                        each_request_body_reading_buffer.len(),
                                                    );
                                                }

                                                if each_request_body_reading_buffer.advanced_bytes > 0 {
                                                    let t = each_request_body_reading_buffer.advanced_bytes.min(rem);
                                                    rem -= t;
                                                }
                                                if rem == 0 {
                                                    reading_buffer.extend_from_slice(each_request_body_reading_buffer.chunk());
                                                    each_request_body_reading_buffer.clear();
                                                    continue
                                                }
                                                if each_request_body_reading_buffer.len() > 0 {
                                                    let l = rem.min(each_request_body_reading_buffer.len());
                                                    rem -= l;
                                                    each_request_body_reading_buffer.advance(l);
                                                    if rem == 0 {
                                                        if each_request_body_reading_buffer.len() > 0 {
                                                            reading_buffer.extend_from_slice(each_request_body_reading_buffer.chunk());
                                                        }
                                                        each_request_body_reading_buffer.clear();
                                                        continue
                                                    }
                                                }
                                                each_request_body_reading_buffer.clear();
                                                #[cfg(feature = "debugging")]
                                                {
                                                    debug!("start draining remaining content length while rem is {rem}");
                                                }
                                                while rem > 0 {
                                                    if reading_buffer.is_empty() {
                                                        reading_buffer.reset();
                                                    }
                                                    if reading_buffer.mut_len() == 0 {
                                                        reserve_buf(reading_buffer);
                                                    }

                                                    let r = match &mut stream {
                                                        #[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
                                                        HttpStream::AsyncSecure(s) => {
                                                            s.read(reading_buffer.chunk_mut()).await
                                                        }
                                                        HttpStream::Async(s) => {
                                                            s.read(reading_buffer.chunk_mut()).await
                                                        }
                                                    };
                                                    if let Ok(r) = r {
                                                        if r == 0 {
                                                            break 'main_loop;
                                                        }
                                                        reading_buffer.advance_mut(r);
                                                        let l = r.min(rem);
                                                        rem -= l;
                                                        reading_buffer.advance(l);
                                                    } else {
                                                        break 'main_loop;
                                                    }
                                                }
                                                #[cfg(feature = "debugging")]
                                                {
                                                    debug!("[end] draining remaining content length");
                                                }
                                            }
                                        }

                                        continue;
                                    }
                                };
                            }
                            FormingRequestResult::ReadMore => {
                                #[cfg(feature = "debugging")]
                                {
                                    tracing::info!("incoming request is not enough: now we need to read more ");
                                }
                                if reading_buffer.len() > get_server_config().max_request_size.min(64 * 1024) {
                                    response_buffer.extend_from_slice(b"HTTP/1.1 431 Request Header Fields Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                                    flush_and_shutdown_write(response_buffer, &mut stream).await;
                                    break 'main_loop;
                                }
                                continue 'main_loop;
                            }
                            FormingRequestResult::Err(_e) => {
                                #[cfg(feature = "debugging")]
                                {
                                    tracing::error!("incoming request has error {:?} \n the request is {:?}",_e,
                                        String::from_utf8_lossy(reading_buffer.chunk())
                                    );
                                }
                                response_buffer.extend_from_slice(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                                flush_and_shutdown_write(response_buffer, &mut stream).await;
                                break 'main_loop
                            }
                        }
                    }

                    if !response_buffer.is_empty() {
                        if handle_responding_http_stream(response_buffer,&mut stream).await.is_err() {
                            break 'main_loop;
                        }
                    }
                    continue 'main_loop;
                }
            }
            each_request_body_reading_buffer.clear();
            if let Some(rb) = reading_buffer_opt.take() {
                PooledWaterBuffer::recycle(rb, BufType::Read);
            }
            if let Some(wb) = response_buffer_opt.take() {
                PooledWaterBuffer::recycle(wb, BufType::Write);
            }
        }

        #[cfg(feature = "use_io_uring")]
        {
            let mut each_request_body_reading_buffer = BodyReadingBuffer::new(er);
            let mut reading_buffer = rb;
            let  response_buffer = wb;

            'main_loop: loop {
                reserve_buf(&mut reading_buffer);

                if let Ok(read_size)
                    = match stream {
                    #[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
                    HttpStream::AsyncSecure(s) => {
                        let (r,b) = s.read(unsafe{reading_buffer.unsafe_clone()}).await;
                        r
                    }
                    HttpStream::Async(s) => {
                        let (r,_) = s.read(unsafe{reading_buffer.unsafe_clone()}).await;
                        r
                    }
                }
                {
                    if read_size == 0 {
                        break 'main_loop;
                    }
                    loop {
                        let buf_bytes = reading_buffer.chunk();
                        #[cfg(feature = "debugging")]
                        {
                            tracing::info!("the new red data is {}",String::from_utf8_lossy(buf_bytes))
                        }

                        if buf_bytes.is_empty() {
                            break;
                        }
                        use crate::{http::request::{IncomingRequest,FormingRequestResult},server::Http1Context};
                        #[cfg(feature = "count_connection_parsing_speed")]
                            let t1 = std::time::SystemTime::now();
                        let request = IncomingRequest::<HS,QS>::new(buf_bytes);
                        #[cfg(feature = "count_connection_parsing_speed")]
                        {
                            let t2 = std::time::SystemTime::now();
                            let dif = t2.duration_since(t1);
                            println!("request from {:?}  parsed in  {:?}",peer,dif);
                        }

                        match request {
                            FormingRequestResult::Success(request) => {
                                #[cfg(feature = "debugging")]
                                {
                                    debug!("new request has been received ");
                                }

                                let total_request_size = request.get_total_headers_length();

                                if let Some(cl) = request.content_length() {
                                    let config = get_server_config().max_request_size;
                                    if *cl + total_request_size > config {
                                        let response = b"HTTP/1.1 413 Payload Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                                        let _ = match stream {
                                            HttpStream::Async(io_stream) => io_stream.write_all(response.as_slice()).await,
                                        };
                                        break 'main_loop;
                                    }
                                }
                                let left_bytes = &buf_bytes[total_request_size..];

                                if !request.headers().has_host {
                                    response_buffer.extend_from_slice(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                                    crate::server::connection::flush_and_shutdown_write(&mut response_buffer, stream).await;
                                    break 'main_loop;
                                }

                                if let Some(&cl) = request.content_length() {
                                    if left_bytes.len() < cl
                                        && request.headers().get_as_bytes("Expect")
                                        .is_some_and(|v| v.eq_ignore_ascii_case(b"100-continue"))
                                    {
                                        response_buffer.extend_from_slice(b"HTTP/1.1 100 Continue\r\n\r\n");
                                        if crate::server::connection::handle_responding(&mut response_buffer, stream).await.is_err() {
                                            break 'main_loop;
                                        }
                                    }
                                }

                                #[cfg(feature = "debugging")]
                                debug!("left bytes {:?}",String::from_utf8_lossy(left_bytes));

                                let mut context =
                                    HttpContext::new(
                                        Protocol::from_http1_context(
                                            Http1Context::new(
                                                stream,
                                                unsafe{response_buffer.unsafe_clone()},
                                                &mut each_request_body_reading_buffer,
                                                left_bytes,
                                                request
                                            )
                                        ),
                                        peer
                                    );

                                #[cfg(feature = "thread_shared_struct")]
                                {
                                    context.thread_shared_struct = Some(shared_factory.clone());
                                }

                                #[cfg(feature = "count_connection_parsing_speed")]
                                    let t1 = std::time::SystemTime::now();

                                _= match context.serve_ef(matcher.clone()).await {
                                    ServingRequestResults::Stop => {break 'main_loop}

                                    ServingRequestResults::Done => {
                                        #[cfg(feature = "count_connection_parsing_speed")]
                                        {
                                            let end = std::time::SystemTime::now();
                                            println!("request from {:?}  served in {:?}",
                                                     peer,
                                                     end.duration_since(t1)
                                            );
                                        }

                                        #[cfg(not(feature = "never_close_connections"))]
                                        {
                                            let connection = context.get_from_headers("Connection").unwrap_or(
                                                Cow::Borrowed("")
                                            );

                                            #[cfg(not(feature = "close_if_not_keep_alive"))]
                                            {
                                                if crate::server::connection::contains_ignore_ascii_case(connection.as_ref(), "Close") {
                                                    if !response_buffer.is_empty() {
                                                        _= handle_responding(
                                                            unsafe{response_buffer.unsafe_clone()},
                                                            stream).await;
                                                    }
                                                    break 'main_loop;
                                                }
                                            }

                                            #[cfg(feature = "close_if_not_keep_alive")]
                                            {
                                                if !contains_ignore_ascii_case(connection.as_ref(),"Keep-Alive") {
                                                    if !response_buffer.is_empty() {
                                                        _= crate::server::connection::handle_responding(
                                                            unsafe{response_buffer.unsafe_clone()},
                                                            stream).await;
                                                    }
                                                    break 'main_loop;
                                                }
                                            }
                                        }

                                        let content_length = context.content_length();
                                        match content_length {
                                            None => {
                                                if reading_buffer.is_empty() {
                                                    reading_buffer.reset();
                                                    break
                                                }
                                                #[cfg(feature = "accept_transfer_chunked")]
                                                {
                                                    if context.is_transfer_chunked() {
                                                        #[cfg(feature = "debugging")]
                                                        {
                                                            debug!("request completed by chunked");
                                                        }
                                                        reading_buffer.clear();
                                                        each_request_body_reading_buffer.clear();
                                                        continue;
                                                    }
                                                }
                                                reading_buffer.advance(total_request_size);
                                                continue
                                            }
                                            Some(content_length) => {
                                                let content_length = *content_length;
                                                reading_buffer.advance(total_request_size);
                                                let mut rem = content_length;
                                                if rem == 0 { continue }
                                                let read_buff_len = reading_buffer.len();
                                                #[cfg(feature = "debugging")]
                                                {
                                                    tracing::info!("consumed {}  advanced bytes : {} remaining after serving request with content length {} while reading buffer is {} while extended bytes is {}",
                                                        each_request_body_reading_buffer.bytes_red_by_buffer,
                                                        each_request_body_reading_buffer.advanced_bytes,
                                                        rem,
                                                        read_buff_len,
                                                        each_request_body_reading_buffer.extended_bytes,
                                                    );
                                                }

                                                if read_buff_len > 0 {
                                                    let td = rem.min(read_buff_len);
                                                    rem -= td;
                                                    reading_buffer.advance(td);
                                                    if rem == 0 {
                                                        each_request_body_reading_buffer.clear();
                                                        continue
                                                    }
                                                }

                                                #[cfg(feature = "debugging")]
                                                {
                                                    debug!("start advancing extended bytes which is {}",each_request_body_reading_buffer.extended_bytes);
                                                }

                                                while each_request_body_reading_buffer.extended_bytes > 0 {
                                                    if each_request_body_reading_buffer.advanced_bytes > 0 {
                                                        let td = each_request_body_reading_buffer.extended_bytes.min(
                                                            each_request_body_reading_buffer.advanced_bytes
                                                        );
                                                        each_request_body_reading_buffer.extended_bytes -= td;
                                                        each_request_body_reading_buffer.advanced_bytes -= td;
                                                        continue
                                                    }
                                                    each_request_body_reading_buffer
                                                        .advance(each_request_body_reading_buffer.extended_bytes);
                                                    each_request_body_reading_buffer.advanced_bytes -= each_request_body_reading_buffer.extended_bytes;
                                                    each_request_body_reading_buffer.extended_bytes = 0;
                                                    break
                                                }

                                                #[cfg(feature = "debugging")]
                                                {
                                                    debug!("end advancing extended bytes ! ");
                                                    tracing::info!("consumed {}  advanced bytes : {} remaining after serving request with content length {} while reading buffer is {} while extended bytes is {} while body buffer len is {}",
                                                        each_request_body_reading_buffer.bytes_red_by_buffer,
                                                        each_request_body_reading_buffer.advanced_bytes,
                                                        rem,
                                                        reading_buffer.len(),
                                                        each_request_body_reading_buffer.extended_bytes,
                                                        each_request_body_reading_buffer.len(),
                                                    );
                                                }

                                                if each_request_body_reading_buffer.advanced_bytes > 0 {
                                                    let t = each_request_body_reading_buffer.advanced_bytes.min(rem);
                                                    rem -= t;
                                                }
                                                if rem == 0 {
                                                    reading_buffer.extend_from_slice(each_request_body_reading_buffer.chunk());
                                                    each_request_body_reading_buffer.clear();
                                                    continue
                                                }
                                                if each_request_body_reading_buffer.len() > 0 {
                                                    let l = rem.min(each_request_body_reading_buffer.len());
                                                    rem -= l;
                                                    each_request_body_reading_buffer.advance(l);
                                                    if rem == 0 {
                                                        if each_request_body_reading_buffer.len() > 0 {
                                                            reading_buffer.extend_from_slice(each_request_body_reading_buffer.chunk());
                                                        }
                                                        each_request_body_reading_buffer.clear();
                                                        continue
                                                    }
                                                }
                                                each_request_body_reading_buffer.clear();
                                                #[cfg(feature = "debugging")]
                                                {
                                                    debug!("start draining remaining content length while rem is {rem}");
                                                }
                                                while rem > 0 {
                                                    let r = match stream {
                                                        #[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
                                                        HttpStream::AsyncSecure(s) => {
                                                            let (r,_) = s.read(unsafe{reading_buffer.unsafe_clone()}).await;
                                                            r
                                                        }
                                                        HttpStream::Async(s) => {
                                                            let (r,_) = s.read(unsafe{reading_buffer.unsafe_clone()}).await;
                                                            r
                                                        }
                                                    };
                                                    if let Ok(r) = r {
                                                        if r == 0 { break 'main_loop; }
                                                        let l = r.min(rem);
                                                        rem -= l;
                                                        reading_buffer.advance(l);
                                                    } else {
                                                        break 'main_loop;
                                                    }
                                                }
                                                #[cfg(feature = "debugging")]
                                                {
                                                    debug!("[end] draining remaining content length");
                                                }
                                            }
                                        }

                                        continue;
                                    }
                                };
                            }
                            FormingRequestResult::ReadMore => {
                                #[cfg(feature = "debugging")]
                                {
                                    tracing::info!("incoming request is not enough: now we need to read more ");
                                }
                                continue 'main_loop;
                            }
                            FormingRequestResult::Err(_e) => {
                                #[cfg(feature = "debugging")]
                                {
                                    tracing::error!("incoming request has error {:?} \n the request is {:?}",_e,
                                        String::from_utf8_lossy(reading_buffer.chunk())
                                    );
                                }
                                response_buffer.extend_from_slice(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                                crate::server::connection::flush_and_shutdown_write(&mut response_buffer, stream).await;
                                break 'main_loop
                            }
                        }
                    }
                    if !response_buffer.is_empty() {
                        if handle_responding(unsafe{response_buffer.unsafe_clone()},stream).await.is_err() {
                            break 'main_loop;
                        }
                    }
                    continue 'main_loop;
                }
                else {
                    break 'main_loop;
                }
            }

            if !response_buffer.is_empty() {
                _= handle_responding(unsafe{response_buffer.unsafe_clone()},stream).await;
            }

            PooledWaterBuffer::recycle(each_request_body_reading_buffer.buffer,BufType::Body);
            PooledWaterBuffer::recycle(reading_buffer,BufType::Read);
            PooledWaterBuffer::recycle(response_buffer,BufType::Write);
        }
    }



    // #[inline(always)]
    // async fn handle_h1_connections
    // <
    //     #[cfg(feature = "use_tokio_send")]
    //     Holder:Send + 'static,
    //     #[cfg(not(feature = "use_tokio_send"))]
    //     Holder,
    //     #[cfg(all(feature = "thread_shared_struct",not(feature = "use_tokio_send")))]
    //     SHARED:Clone,
    //
    //
    //     #[cfg(all(feature = "thread_shared_struct",feature = "use_tokio_send"))]
    //     SHARED:Clone + Send + 'static,
    //     const HS:usize,
    //     const QS:usize,>
    // (mut stream:HttpStream,peer:&SocketAddr,
    //  #[cfg(feature = "thread_shared_struct")]
    //   _controller:&'static  CapsuleWaterController<Holder,SHARED,HS,QS>,
    //  #[cfg(not(feature = "thread_shared_struct"))]
    //  _controller:&'static  CapsuleWaterController<Holder,HS,QS>,
    //  #[cfg(feature = "thread_shared_struct")]
    //  shared_factory:SHARED,
    //  #[cfg(feature = "thread_shared_struct")]
    //  matcher:Matcher<Holder,SHARED,HS,QS>,
    //  #[cfg(not(feature = "thread_shared_struct"))]
    //  matcher:Matcher<Holder,HS,QS>
    // )
    // {
    //
    //     use crate::server::io::buf::{PooledWaterBuffer,PooledBufferType as BufType};
    //     #[cfg(feature = "use_io_uring")]
    //     let mut er_pool = PooledWaterBuffer::new(BufType::Body);
    //     #[cfg(feature = "use_io_uring")]
    //     let er  = er_pool.take_inner();
    //     #[cfg(feature = "use_io_uring")]
    //     let mut rb_pool = PooledWaterBuffer::new(BufType::Read);
    //     #[cfg(feature = "use_io_uring")]
    //     let mut wb_pool = PooledWaterBuffer::new(BufType::Write);
    //     #[cfg(feature = "use_io_uring")]
    //     let rb  = rb_pool.take_inner();
    //     #[cfg(feature = "use_io_uring")]
    //     let wb  = wb_pool.take_inner();
    //     #[cfg(not(feature = "use_io_uring"))]
    //     {
    //         use futures::FutureExt;
    //
    //         let mut each_request_body_reading_buffer = BodyReadingBuffer::empty();
    //         let mut reading_buffer_opt: Option<BytesMut> = None;
    //         let mut response_buffer_opt: Option<BytesMut> = None;
    //         #[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send")))]
    //         let mut hot_guard = HotConnGuard::new();
    //
    //         'main_loop: loop {
    //             // On plaintext idle connections, release read/write buffers back to the
    //             // thread-local pool while parked in `readable().await`, so idle sockets
    //             // hold zero heap buffer memory (critical at 1M connections).
    //             #[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send")))]
    //             let mut offload_now = false;
    //             let read_size: usize = match &mut stream {
    //                 HttpStream::Async(s) if reading_buffer_opt.as_ref().is_none_or(|b| b.is_empty()) => {
    //                     let mut rb = reading_buffer_opt
    //                         .take()
    //                         .unwrap_or_else(|| PooledWaterBuffer::new(BufType::Read).take_inner());
    //                     rb.reset();
    //                     loop {
    //                         match s.try_read(rb.chunk_mut()) {
    //                             Ok(n) => {
    //                                 reading_buffer_opt = Some(rb);
    //                                 break n;
    //                             }
    //                             Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
    //                                 // Flush accumulated responses only once the socket has no more
    //                                 // buffered requests (restores cross-read write coalescing), then
    //                                 // recycle both buffers while actually parking idle.
    //                                 PooledWaterBuffer::recycle(rb, BufType::Read);
    //                                 if let Some(mut wb) = response_buffer_opt.take() {
    //                                     if !wb.is_empty() {
    //                                         if handle_responding(&mut wb, s).await.is_err() {
    //                                             PooledWaterBuffer::recycle(wb, BufType::Write);
    //                                             break 'main_loop;
    //                                         }
    //                                     }
    //                                     PooledWaterBuffer::recycle(wb, BufType::Write);
    //                                 }
    //                                 #[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send")))]
    //                                 if hot_guard.should_offload() {
    //                                     offload_now = true;
    //                                     break 0;
    //                                 }
    //                                 if s.readable().await.is_err() {
    //                                     break 'main_loop;
    //                                 }
    //                                 rb = PooledWaterBuffer::new(BufType::Read).take_inner();
    //                                 rb.reset();
    //                             }
    //                             Err(_) => {
    //                                 PooledWaterBuffer::recycle(rb, BufType::Read);
    //                                 break 'main_loop;
    //                             }
    //                         }
    //                     }
    //                 }
    //                 _ => {
    //                     let reading_buffer = reading_buffer_opt
    //                         .get_or_insert_with(|| PooledWaterBuffer::new(BufType::Read).take_inner());
    //                     reserve_buf(reading_buffer);
    //                     match stream.poll_read(reading_buffer).now_or_never() {
    //                         None => {
    //                             if let Some(wb) = response_buffer_opt.as_mut() {
    //                                 if !wb.is_empty() {
    //                                     if handle_responding_http_stream(wb, &mut stream).await.is_err() {
    //                                         break 'main_loop;
    //                                     }
    //                                 }
    //                             }
    //                             match stream.read(reading_buffer).await {
    //                                 Ok(n)  => n,
    //                                 _ => break 'main_loop, // Connection closed or error
    //                             }
    //                         }
    //                         // Case B: Data was already sitting in the OS buffer
    //                         Some(Ok(n)) => n,
    //                         Some(Err(_)) => break 'main_loop,
    //                     }
    //                 }
    //             };
    //             #[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send")))]
    //             if offload_now {
    //                 let owned_tcp = match stream {
    //                     HttpStream::Async(t) => t,
    //                     #[cfg(feature = "support_tls")]
    //                     _ => unreachable!(),
    //                 };
    //                 match owned_tcp.into_std() {
    //                     Ok(std_tcp) => {
    //                         match crate::server::local_dist::try_offload(hot_guard.worker_id, std_tcp, *peer) {
    //                             Ok(()) => return,
    //                             Err(std_tcp) => match TcpStream::from_std(std_tcp) {
    //                                 Ok(tokio_tcp) => stream = HttpStream::Async(tokio_tcp),
    //                                 Err(_) => return,
    //                             },
    //                         }
    //                     }
    //                     Err(_) => return,
    //                 }
    //                 let s_re = match &mut stream {
    //                     HttpStream::Async(t) => t,
    //                     #[cfg(feature = "support_tls")]
    //                     _ => unreachable!(),
    //                 };
    //                 if s_re.readable().await.is_err() {
    //                     break 'main_loop;
    //                 }
    //                 continue 'main_loop;
    //             }
    //             if read_size == 0 {
    //                 if let Some(wb) = response_buffer_opt.as_mut() {
    //                     if !wb.is_empty() {
    //                         _ = handle_responding_http_stream(wb, &mut stream).await;
    //                     }
    //                 }
    //                 break 'main_loop;
    //             }
    //             let reading_buffer = reading_buffer_opt
    //                 .get_or_insert_with(|| PooledWaterBuffer::new(BufType::Read).take_inner());
    //             let response_buffer = response_buffer_opt
    //                 .get_or_insert_with(|| PooledWaterBuffer::new(BufType::Write).take_inner());
    //             {
    //                 #[cfg(feature = "debugging")]
    //                 {
    //                     debug!("new red data is {:?}",String::from_utf8_lossy(reading_buffer.chunk()));
    //                 }
    //                 reading_buffer.advance_mut(read_size);
    //
    //
    //
    //
    //                 let write_flush_threshold = {
    //                     let conf = get_server_config();
    //                     conf.max_buffer_size_for_cache_writing_buffers
    //                         .max(conf.default_write_buffer_size)
    //                 };
    //                 loop {
    //                     if response_buffer.len() >= write_flush_threshold {
    //                         if handle_responding_http_stream(response_buffer, &mut stream).await.is_err() {
    //                             break 'main_loop;
    //                         }
    //                     }
    //                     let buf_bytes = reading_buffer.chunk();
    //
    //                     #[cfg(feature = "debugging")]
    //                     {
    //                         tracing::info!("the new red data is {}",String::from_utf8_lossy(buf_bytes))
    //                     }
    //
    //                     if buf_bytes.is_empty() { break }
    //                     #[cfg(feature = "count_connection_parsing_speed")]
    //                         let t1 = std::time::SystemTime::now();
    //
    //                     let request =
    //                         IncomingRequest::<HS,QS>::new(buf_bytes);
    //                     #[cfg(feature = "count_connection_parsing_speed")]
    //                     {
    //                         let t2 = std::time::SystemTime::now();
    //                         let dif = t2.duration_since(t1);
    //                         println!("request from {:?}  parsed in  {:?}",peer,dif);
    //
    //                     }
    //
    //
    //                     match request {
    //                         FormingRequestResult::Success(request) => {
    //
    //                             #[cfg(feature = "debugging")]
    //                             {
    //                                 debug!("new request has been received ");
    //                             }
    //
    //                             let total_request_size = request.get_total_headers_length();
    //
    //                             if let Some(cl) = request.content_length() {
    //                                 let config = get_server_config().max_request_size;
    //                                 if *cl + total_request_size  >  config {
    //                                     let response = b"HTTP/1.1 413 Payload Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    //                                     response_buffer.extend_from_slice(response);
    //                                     flush_and_shutdown_write(response_buffer, &mut stream).await;
    //                                     break 'main_loop;
    //                                 }
    //                             }
    //                             let left_bytes = &buf_bytes[total_request_size..];
    //
    //                             if !request.headers().has_host {
    //                                 response_buffer.extend_from_slice(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    //                                 flush_and_shutdown_write(response_buffer, &mut stream).await;
    //                                 break 'main_loop;
    //                             }
    //
    //                             if let Some(&cl) = request.content_length() {
    //                                 if left_bytes.len() < cl
    //                                     && request.headers().get_as_bytes("Expect")
    //                                     .is_some_and(|v| v.eq_ignore_ascii_case(b"100-continue"))
    //                                 {
    //                                     response_buffer.extend_from_slice(b"HTTP/1.1 100 Continue\r\n\r\n");
    //                                     if handle_responding_http_stream(response_buffer, &mut stream).await.is_err() {
    //                                         break 'main_loop;
    //                                     }
    //                                 }
    //                             }
    //
    //
    //                             #[cfg(feature = "debugging")]
    //                             debug!("left bytes {:?}",String::from_utf8_lossy(left_bytes));
    //                             #[cfg(feature = "thread_shared_struct")]
    //                                 let mut context = HttpContext::<Holder,SHARED, HS, QS>::new(
    //                                 Protocol::Http1(Http1Context::new(&mut stream,
    //                                                                   response_buffer,
    //                                                                   &mut each_request_body_reading_buffer,
    //                                                                   left_bytes,
    //                                                                   request)),
    //                                 peer
    //                             );
    //
    //                             #[cfg(not(feature = "thread_shared_struct"))]
    //                                 let mut context = HttpContext::<Holder, HS, QS>::new(
    //                                 Protocol::Http1(Http1Context::new(
    //                                     &mut stream,
    //                                     response_buffer,
    //                                     &mut each_request_body_reading_buffer,
    //                                     left_bytes,
    //                                     request
    //                                 )
    //                                 ),
    //                                 peer
    //                             );
    //
    //                             #[cfg(feature = "thread_shared_struct")]
    //                             {
    //                                 context.thread_shared_struct = Some(shared_factory.clone());
    //                             }
    //
    //                             #[cfg( feature = "count_connection_parsing_speed")]
    //                                 let t1 = std::time::SystemTime::now();
    //
    //
    //                             _= match  context.serve_ef(matcher.clone()).await {
    //
    //                                 ServingRequestResults::Stop => { break 'main_loop; }
    //
    //                                 ServingRequestResults::Done => {
    //                                     #[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send")))]
    //                                     hot_guard.record_request();
    //
    //                                     #[cfg( feature = "count_connection_parsing_speed")]
    //                                     {
    //                                         let end = std::time::SystemTime::now();
    //                                         println!("request from {:?}  served in {:?}",
    //                                                  peer,
    //                                                  end.duration_since(t1)
    //                                         );
    //                                     }
    //
    //                                     #[cfg(not(feature = "never_close_connections"))]
    //                                     {
    //                                           let conn_bytes = context.get_from_headers_as_bytes("Connection").unwrap_or(&[]);
    //
    //                                           #[cfg(not(feature = "close_if_not_keep_alive"))]
    //                                           {
    //                                               if bytes_contains_ignore_ascii_case(conn_bytes, b"close") {
    //                                                   if !response_buffer.is_empty() {
    //                                                       _= flush_and_shutdown_write(response_buffer,&mut stream).await;
    //                                                   }
    //                                                   break 'main_loop;
    //                                               }
    //                                           }
    //
    //                                           #[cfg(feature = "close_if_not_keep_alive")]
    //                                           {
    //                                               if !bytes_contains_ignore_ascii_case(conn_bytes, b"keep-alive") {
    //                                                   if !response_buffer.is_empty() {
    //                                                       _= handle_responding_http_stream(response_buffer, &mut stream).await;
    //                                                   }
    //                                                   break 'main_loop;
    //                                               }
    //                                           }
    //                                       }
    //
    //
    //
    //
    //                                     let content_length = context.content_length();
    //
    //                                     match content_length {
    //                                         None => {
    //                                             #[cfg(feature = "accept_transfer_chunked")]
    //                                             if context.is_transfer_chunked() {
    //                                                 #[cfg(feature = "debugging")]
    //                                                 {
    //                                                     debug!("request completed by chunked");
    //                                                 }
    //                                                 reading_buffer.clear();
    //                                                 each_request_body_reading_buffer.clear();
    //                                                 continue;
    //                                             }
    //
    //                                             reading_buffer.advance(total_request_size);
    //                                             if reading_buffer.is_empty() { reading_buffer.clear(); continue 'main_loop ;}
    //                                             continue;
    //                                         }
    //                                         Some(content_length) => {
    //
    //                                             let content_length = *content_length;
    //                                             reading_buffer.advance(total_request_size);
    //                                             let mut rem = content_length;
    //                                             if rem == 0 { continue }
    //                                             // advancing reading buffer length if there is remaining
    //                                             let read_buff_len = reading_buffer.len();
    //                                             #[cfg(feature = "debugging")]
    //                                             {
    //                                                 tracing::info!("\
    //                                               \
    //                                               \
    //                                               consumed {}  advanced bytes : {} remaining after serving request with content length {} while reading\
    //                                                buffer is {} while extended bytes is {}"
    //                                                   ,
    //                                                   each_request_body_reading_buffer.bytes_red_by_buffer,
    //                                                   each_request_body_reading_buffer.advanced_bytes,
    //                                                 rem,
    //                                                   read_buff_len,
    //                                                   each_request_body_reading_buffer.extended_bytes,
    //                                               );
    //                                             }
    //
    //
    //                                             if read_buff_len > 0 {
    //                                                 let td = rem.min(read_buff_len);
    //                                                 rem -= td;
    //                                                 reading_buffer.advance(td);
    //                                                 if rem == 0 {
    //                                                     each_request_body_reading_buffer.clear();
    //                                                     continue
    //                                                 }
    //                                             }
    //
    //                                             #[cfg(feature = "debugging")]
    //                                             {
    //                                                 debug!("start advancing extended bytes which is {}",each_request_body_reading_buffer.extended_bytes);
    //                                             }
    //
    //                                             while each_request_body_reading_buffer.extended_bytes > 0 {
    //                                                 if each_request_body_reading_buffer.advanced_bytes > 0 {
    //                                                     let td = each_request_body_reading_buffer.extended_bytes.min(
    //                                                         each_request_body_reading_buffer.advanced_bytes
    //                                                     );
    //                                                     each_request_body_reading_buffer.extended_bytes -= td;
    //                                                     each_request_body_reading_buffer.advanced_bytes -= td;
    //                                                     continue
    //                                                 }
    //                                                 each_request_body_reading_buffer
    //                                                     .advance(each_request_body_reading_buffer.extended_bytes);
    //                                                 each_request_body_reading_buffer.advanced_bytes -=  each_request_body_reading_buffer.extended_bytes;
    //                                                 each_request_body_reading_buffer.extended_bytes = 0;
    //                                                 break
    //                                             }
    //
    //                                             #[cfg(feature = "debugging")]
    //                                             {
    //                                                 debug!("end advancing extended bytes ! ");
    //                                                 tracing::info!("\
    //                                               \
    //                                               \
    //                                               consumed {}  advanced bytes : {} remaining after serving request with content length {} while reading \
    //                                                buffer is {} while extended bytes is {} while body buffer len is {}"
    //                                                   ,
    //                                                   each_request_body_reading_buffer.bytes_red_by_buffer,
    //                                                   each_request_body_reading_buffer.advanced_bytes,
    //                                                   rem,
    //                                                   reading_buffer.len(),
    //                                                   each_request_body_reading_buffer.extended_bytes,
    //                                                   each_request_body_reading_buffer.len(),
    //                                               );
    //                                             }
    //
    //                                             if each_request_body_reading_buffer.advanced_bytes > 0 {
    //                                                 let t = each_request_body_reading_buffer.advanced_bytes.min(rem);
    //                                                 rem-=t;
    //                                             }
    //                                             if rem == 0 {
    //                                                 reading_buffer.extend_from_slice(each_request_body_reading_buffer.chunk());
    //                                                 each_request_body_reading_buffer.clear();
    //                                                 continue
    //                                             }
    //                                             if each_request_body_reading_buffer.len() >  0 {
    //                                                 let l = rem.min(each_request_body_reading_buffer.len());
    //                                                 rem-=l;
    //                                                 each_request_body_reading_buffer.advance(l);
    //                                                 if rem == 0 {
    //                                                     if each_request_body_reading_buffer.len() > 0 {
    //                                                         reading_buffer.extend_from_slice(each_request_body_reading_buffer.chunk());
    //                                                     }
    //                                                     each_request_body_reading_buffer.clear();
    //                                                     continue
    //                                                 }
    //                                             }
    //                                             each_request_body_reading_buffer.clear();
    //                                             #[cfg(feature = "debugging")]
    //                                             {
    //                                                 debug!("start draining remaining content length while rem is {rem}");
    //                                             }
    //                                             while rem > 0 {
    //                                                 if reading_buffer.is_empty() {
    //                                                     reading_buffer.reset();
    //                                                 }
    //                                                 if reading_buffer.mut_len() == 0 {
    //                                                     reserve_buf(reading_buffer);
    //                                                 }
    //
    //                                                 let r = match &mut stream {
    //                                                     #[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
    //                                                     HttpStream::AsyncSecure(s) => {
    //                                                         s.read(reading_buffer.chunk_mut()).await
    //                                                     }
    //                                                     HttpStream::Async(s) => {
    //                                                         let r = s.read(reading_buffer.chunk_mut()).await;
    //
    //                                                         r
    //
    //                                                     }
    //
    //                                                 };
    //                                                 if let Ok( r) = r {
    //                                                     if r == 0 {
    //                                                         break 'main_loop;
    //                                                     }
    //                                                     reading_buffer.advance_mut(r);
    //                                                     let l = r.min(rem);
    //                                                     rem -= l;
    //                                                     reading_buffer.advance(l);
    //                                                 } else {                         break 'main_loop; }
    //                                             }
    //                                             #[cfg(feature = "debugging")]
    //                                             {
    //                                                 debug!("[end] draining remaining content length");
    //                                             }
    //                                         }
    //
    //                                     }
    //
    //
    //                                     continue;
    //                                 }
    //                             };
    //
    //
    //                         }
    //                         FormingRequestResult::ReadMore => {
    //                             #[cfg(feature = "debugging")]
    //                             {
    //                                 tracing::info!("incoming request is not enough: now we need to read more ");
    //                             }
    //                             if reading_buffer.len() > get_server_config().max_request_size.min(64 * 1024) {
    //                                 response_buffer.extend_from_slice(b"HTTP/1.1 431 Request Header Fields Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    //                                 flush_and_shutdown_write(response_buffer, &mut stream).await;
    //                                 break 'main_loop;
    //                             }
    //                             continue 'main_loop;
    //                         }
    //                         FormingRequestResult::Err(_e) => {
    //
    //                             #[cfg(feature = "debugging")]
    //                             {
    //                                 tracing::error!("incoming request has error {:?} \n the request is {:?}",_e,
    //                                 String::from_utf8_lossy(reading_buffer.chunk())
    //                               );
    //                             }
    //                             response_buffer.extend_from_slice(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    //                             flush_and_shutdown_write(response_buffer, &mut stream).await;
    //                             break 'main_loop
    //                         }
    //                     }
    //                 }
    //
    //                 if   !response_buffer.is_empty() {
    //                     if  handle_responding_http_stream(response_buffer,&mut stream).await.is_err() {
    //                         break 'main_loop;
    //                     }
    //                 }
    //                 continue 'main_loop;
    //             }
    //         }
    //         each_request_body_reading_buffer.clear();
    //         if let Some(rb) = reading_buffer_opt.take() {
    //             PooledWaterBuffer::recycle(rb, BufType::Read);
    //         }
    //         if let Some(wb) = response_buffer_opt.take() {
    //             PooledWaterBuffer::recycle(wb, BufType::Write);
    //         }
    //     }
    //
    //
    //
    //    #[cfg(feature = "use_io_uring")]
    //    {
    //
    //        let mut each_request_body_reading_buffer =
    //            BodyReadingBuffer::new(er);
    //        let mut reading_buffer = rb;
    //        let  response_buffer = wb;
    //
    //       'main_loop: loop {
    //           reserve_buf(&mut reading_buffer);
    //
    //           if let Ok(read_size)
    //               = match stream {
    //               #[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
    //               HttpStream::AsyncSecure(s) => {
    //
    //                   let (r,b) = s.read(unsafe{reading_buffer.unsafe_clone()}).await;
    //                   r
    //               }
    //               HttpStream::Async(s) => {
    //                   let (r,_) = s.read(unsafe{reading_buffer.unsafe_clone()}).await;
    //                   r
    //               }
    //           }
    //           {
    //               // when connection is closed
    //               if read_size == 0 {
    //                   break 'main_loop;
    //               }
    //               loop {
    //                   let buf_bytes = reading_buffer.chunk();
    //                   // each_request_body_reading_buffer.clear();
    //                   #[cfg(feature = "debugging")]
    //                   {
    //                       tracing::info!("the new red data is {}",String::from_utf8_lossy(buf_bytes))
    //                   }
    //
    //                   if buf_bytes.is_empty() {
    //
    //                       break;
    //                   }
    //                   use crate::{http::request::{IncomingRequest,FormingRequestResult},server::Http1Context};
    //                   #[cfg(feature = "count_connection_parsing_speed")]
    //                       let t1 = std::time::SystemTime::now();
    //                   let request =
    //                       IncomingRequest::<HS,QS>::new(buf_bytes);
    //                   #[cfg(feature = "count_connection_parsing_speed")]
    //                   {
    //                       let t2 = std::time::SystemTime::now();
    //                       let dif = t2.duration_since(t1);
    //                       println!("request from {:?}  parsed in  {:?}",peer,dif);
    //
    //                   }
    //
    //
    //                   match request {
    //                       FormingRequestResult::Success(request) => {
    //
    //                           #[cfg(feature = "debugging")]
    //                           {
    //                               debug!("new request has been received ");
    //                           }
    //
    //                           let total_request_size = request.get_total_headers_length();
    //
    //                           if let Some(cl) = request.content_length() {
    //                               let config = get_server_config().max_request_size;
    //                               if *cl +  total_request_size >  config {
    //                                   let response = b"HTTP/1.1 413 Payload Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    //                                   let _ = match stream {
    //                                       HttpStream::Async(io_stream) => io_stream.write_all(response.as_slice()).await,
    //                                   };
    //                                   break 'main_loop;
    //                               }
    //                           }
    //                           let left_bytes = &buf_bytes[total_request_size..];
    //
    //                           if !request.headers().has_host {
    //                               response_buffer.extend_from_slice(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    //                               crate::server::connection::flush_and_shutdown_write(&mut response_buffer, stream).await;
    //                               break 'main_loop;
    //                           }
    //
    //                           if let Some(&cl) = request.content_length() {
    //                               if left_bytes.len() < cl
    //                                   && request.headers().get_as_bytes("Expect")
    //                                   .is_some_and(|v| v.eq_ignore_ascii_case(b"100-continue"))
    //                               {
    //                                   response_buffer.extend_from_slice(b"HTTP/1.1 100 Continue\r\n\r\n");
    //                                   if crate::server::connection::handle_responding(&mut response_buffer, stream).await.is_err() {
    //                                       break 'main_loop;
    //                                   }
    //                               }
    //                           }
    //
    //                           #[cfg(feature = "debugging")]
    //                           debug!("left bytes {:?}",String::from_utf8_lossy(left_bytes));
    //
    //
    //                               let mut context =
    //                               HttpContext::new(
    //                                   Protocol::from_http1_context(
    //                                       Http1Context::new(
    //                                           stream,
    //                                           unsafe{response_buffer.unsafe_clone()},
    //                                           &mut each_request_body_reading_buffer,
    //                                           left_bytes,
    //                                           request
    //                                       )
    //                                   ),
    //                                   peer
    //                               );
    //
    //
    //                           #[cfg(feature = "thread_shared_struct")]
    //                           {
    //                               context.thread_shared_struct = Some(shared_factory.clone());
    //                           }
    //
    //                           #[cfg( feature = "count_connection_parsing_speed")]
    //                           let t1 = std::time::SystemTime::now();
    //
    //                           _= match  context.serve_ef(matcher.clone()).await {
    //
    //                               ServingRequestResults::Stop => {break 'main_loop}
    //
    //                               ServingRequestResults::Done => {
    //
    //                                   #[cfg( feature = "count_connection_parsing_speed")]
    //                                   {
    //                                       let end = std::time::SystemTime::now();
    //                                       println!("request from {:?}  served in {:?}",
    //                                                peer,
    //                                                end.duration_since(t1)
    //                                       );
    //                                   }
    //
    //                                   #[cfg(not(feature = "never_close_connections"))]
    //                                   {
    //
    //
    //                                       let connection = context.get_from_headers("Connection").unwrap_or(
    //                                           Cow::Borrowed("")
    //                                       );
    //
    //                                       #[cfg(not(feature = "close_if_not_keep_alive"))]
    //                                       {
    //                                           if crate::server::connection::contains_ignore_ascii_case(connection.as_ref(), "Close") {
    //                                               if !response_buffer.is_empty() {
    //
    //                                                   _= handle_responding(
    //                                                       unsafe{response_buffer.unsafe_clone()},
    //                                                       stream).await;
    //                                               }
    //                                               break 'main_loop;
    //                                           }
    //                                       }
    //
    //                                       #[cfg(feature = "close_if_not_keep_alive")]
    //                                       {
    //                                           if !contains_ignore_ascii_case(connection.as_ref(),"Keep-Alive") {
    //                                               if !response_buffer.is_empty() {
    //                                                   _= crate::server::connection::handle_responding(
    //                                                       unsafe{response_buffer.unsafe_clone()},
    //                                                       stream).await;                                                  }
    //                                               break 'main_loop;
    //                                           }
    //                                       }
    //                                   }
    //
    //                                   let content_length = context.content_length();
    //                                   match content_length {
    //                                       None => {
    //                                           if reading_buffer.is_empty() {
    //                                               reading_buffer.reset();
    //                                               break
    //                                           }
    //                                           #[cfg(feature = "accept_transfer_chunked")]
    //                                           {
    //                                               if context.is_transfer_chunked() {
    //                                                   #[cfg(feature = "debugging")]
    //                                                   {
    //                                                       debug!("request completed by chunked");
    //                                                   }
    //                                                   reading_buffer.clear();
    //                                                   each_request_body_reading_buffer.clear();
    //                                                   continue;
    //                                               }
    //                                           }
    //                                           reading_buffer.advance(total_request_size);
    //                                           continue
    //                                       }
    //                                       Some(content_length) => {
    //                                           let content_length = *content_length;
    //                                           reading_buffer.advance(total_request_size);
    //                                           let mut rem = content_length;
    //                                           if rem == 0 { continue }
    //                                           // advancing reading buffer length if there is remaining
    //                                           let read_buff_len = reading_buffer.len();
    //                                           #[cfg(feature = "debugging")]
    //                                           {
    //                                               tracing::info!("\
    //                                               \
    //                                               \
    //                                               consumed {}  advanced bytes : {} remaining after serving request with content length {} while reading\
    //                                                buffer is {} while extended bytes is {}"
    //                                                   ,
    //                                                   each_request_body_reading_buffer.bytes_red_by_buffer,
    //                                                   each_request_body_reading_buffer.advanced_bytes,
    //                                                 rem,
    //                                                   read_buff_len,
    //                                                   each_request_body_reading_buffer.extended_bytes,
    //                                               );
    //                                           }
    //
    //
    //                                           if read_buff_len > 0 {
    //                                               let td = rem.min(read_buff_len);
    //                                               rem -= td;
    //                                               reading_buffer.advance(td);
    //                                               if rem == 0 {
    //                                                   each_request_body_reading_buffer.clear();
    //                                                   continue
    //                                               }
    //                                           }
    //
    //                                           #[cfg(feature = "debugging")]
    //                                           {
    //                                               debug!("start advancing extended bytes which is {}",each_request_body_reading_buffer.extended_bytes);
    //                                           }
    //
    //                                           while each_request_body_reading_buffer.extended_bytes > 0 {
    //                                                if each_request_body_reading_buffer.advanced_bytes > 0 {
    //                                                    let td = each_request_body_reading_buffer.extended_bytes.min(
    //                                                        each_request_body_reading_buffer.advanced_bytes
    //                                                    );
    //                                                    each_request_body_reading_buffer.extended_bytes -= td;
    //                                                    each_request_body_reading_buffer.advanced_bytes -= td;
    //                                                    continue
    //                                                }
    //                                                each_request_body_reading_buffer
    //                                                    .advance(each_request_body_reading_buffer.extended_bytes);
    //                                                each_request_body_reading_buffer.advanced_bytes -=  each_request_body_reading_buffer.extended_bytes;
    //                                                each_request_body_reading_buffer.extended_bytes = 0;
    //                                                break
    //                                            }
    //
    //                                           #[cfg(feature = "debugging")]
    //                                           {
    //                                               debug!("end advancing extended bytes ! ");
    //                                               tracing::info!("\
    //                                               \
    //                                               \
    //                                               consumed {}  advanced bytes : {} remaining after serving request with content length {} while reading \
    //                                                buffer is {} while extended bytes is {} while body buffer len is {}"
    //                                                   ,
    //                                                   each_request_body_reading_buffer.bytes_red_by_buffer,
    //                                                   each_request_body_reading_buffer.advanced_bytes,
    //                                                   rem,
    //                                                   reading_buffer.len(),
    //                                                   each_request_body_reading_buffer.extended_bytes,
    //                                                   each_request_body_reading_buffer.len(),
    //                                               );
    //                                           }
    //
    //                                           if each_request_body_reading_buffer.advanced_bytes > 0 {
    //                                               let t = each_request_body_reading_buffer.advanced_bytes.min(rem);
    //                                               rem-=t;
    //                                           }
    //                                           if rem == 0 {
    //                                               reading_buffer.extend_from_slice(each_request_body_reading_buffer.chunk());
    //                                               each_request_body_reading_buffer.clear();
    //                                               continue
    //                                           }
    //                                           if each_request_body_reading_buffer.len() >  0 {
    //                                               let l = rem.min(each_request_body_reading_buffer.len());
    //                                               rem-=l;
    //                                               each_request_body_reading_buffer.advance(l);
    //                                               if rem == 0 {
    //                                                   if each_request_body_reading_buffer.len() > 0 {
    //                                                       reading_buffer.extend_from_slice(each_request_body_reading_buffer.chunk());
    //                                                   }
    //                                                   each_request_body_reading_buffer.clear();
    //                                                   continue
    //                                               }
    //                                           }
    //                                           each_request_body_reading_buffer.clear();
    //                                           #[cfg(feature = "debugging")]
    //                                           {
    //                                               debug!("start draining remaining content length while rem is {rem}");
    //                                           }
    //                                           while rem > 0 {
    //
    //                                               let r = match stream {
    //                                                   #[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
    //                                                   HttpStream::AsyncSecure(s) => {
    //                                                       let (r,_) = s.read(unsafe{reading_buffer.unsafe_clone()}).await ;
    //                                                       r
    //                                                   }
    //                                                   HttpStream::Async(s) => {
    //                                                       let (r,_) = s.read(unsafe{reading_buffer.unsafe_clone()}).await ;
    //                                                       r
    //                                                   }
    //                                               };
    //                                               if let Ok( r) = r {
    //                                                   if r == 0 { break 'main_loop; }
    //                                                   let l = r.min(rem);
    //                                                   rem -= l;
    //                                                   reading_buffer.advance(l);
    //                                               } else {  break 'main_loop; }
    //                                           }
    //                                           #[cfg(feature = "debugging")]
    //                                           {
    //                                               debug!("[end] draining remaining content length");
    //                                           }
    //                                       }
    //
    //                                   }
    //
    //
    //                                   continue;
    //                               }
    //                           };
    //
    //
    //                       }
    //                       FormingRequestResult::ReadMore => {
    //                           #[cfg(feature = "debugging")]
    //                           {
    //                               tracing::info!("incoming request is not enough: now we need to read more ");
    //                           }
    //                           continue 'main_loop;
    //                       }
    //                       FormingRequestResult::Err(_e) => {
    //                           #[cfg(feature = "debugging")]
    //                           {
    //                               tracing::error!("incoming request has error {:?} \n the request is {:?}",_e,
    //                                 String::from_utf8_lossy(reading_buffer.chunk())
    //                               );
    //                           }
    //                           response_buffer.extend_from_slice(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    //                           crate::server::connection::flush_and_shutdown_write(&mut response_buffer, stream).await;
    //                           break 'main_loop
    //
    //                       }
    //                   }
    //               }
    //               if !response_buffer.is_empty() {
    //                   if  handle_responding(unsafe{response_buffer.unsafe_clone()},stream).await.is_err() {
    //                       break 'main_loop;
    //                   }
    //               }
    //               continue 'main_loop;
    //           }
    //           else {
    //               break 'main_loop;
    //           }
    //       }
    //
    //        if !response_buffer.is_empty() {
    //            _= handle_responding(unsafe{response_buffer.unsafe_clone()},stream).await;
    //        }
    //
    //        PooledWaterBuffer::recycle(each_request_body_reading_buffer.buffer,BufType::Body);
    //        PooledWaterBuffer::recycle(reading_buffer,BufType::Read);
    //        PooledWaterBuffer::recycle(response_buffer,BufType::Write);
    //   }
    //
    //
    // }
}




#[cfg(feature = "use_io_uring")]
#[inline(always)]
pub (crate) async fn handle_responding<'e>
(response_buf:BytesMut,stream:&mut HttpStream) ->Result<BytesMut,&'e str>{

    #[cfg(feature = "debugging")]
    {
        tracing::trace!("[Response] Sending to The client {:?}",
          String::from_utf8_lossy(response_buf.chunk())
        );
    }
    match stream {
        #[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
        HttpStream::AsyncSecure(h) => {
            todo!()
        }
        HttpStream::Async(h) => {

           let (r,mut b) =  h.write_all(response_buf).await;
            if r.is_err() { return Err("can not write data to given buffer")}
             b.clear();
            return  Ok(b);
        }
    };

}


#[cfg(not(feature = "use_io_uring"))]
#[inline(always)]
pub (crate) async fn handle_responding<'e,
    Stream:AsyncWrite+Unpin,

>
(response_buf:&mut BytesMut,stream:&mut Stream) ->Result<(),&'e str>{
    #[cfg(feature = "debugging")]
    {
        tracing::trace!("[Response] Sending to The client {:?}",
          String::from_utf8_lossy(response_buf.chunk())
        );
    }
    if let Err(_) = stream.write_all(&response_buf).await {
        return Err("can not write data to given buffer");
    }
    if let Err(_) = stream.flush().await {
        return Err("can not flush data to stream");
    }
    response_buf.clear();
    let conf = crate::server::get_server_config();
    shrink_if_bloated(
        response_buf,
        conf.max_buffer_size_for_cache_writing_buffers
            .max(conf.default_write_buffer_size),
        conf.default_write_buffer_size,
    );
    Ok(())
}

#[cfg(not(feature = "use_io_uring"))]
#[inline(always)]
pub(crate) async fn handle_responding_http_stream<'e>(
    response_buf: &mut BytesMut,
    stream: &mut HttpStream,
) -> Result<(), &'e str> {
    #[allow(irrefutable_let_patterns)]
    if let HttpStream::Async(s) = stream {
        let mut written = 0usize;
        let total = response_buf.len();
        while written < total {
            match s.try_write(&response_buf[written..]) {
                Ok(0) => return Err("can not write data to given buffer"),
                Ok(n) => written += n,
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    if s.write_all(&response_buf[written..]).await.is_err() {
                        return Err("can not write data to given buffer");
                    }
                    break;
                }
                Err(_) => return Err("can not write data to given buffer"),
            }
        }
        response_buf.clear();
        let conf = crate::server::get_server_config();
        shrink_if_bloated(
            response_buf,
            conf.max_buffer_size_for_cache_writing_buffers
                .max(conf.default_write_buffer_size),
            conf.default_write_buffer_size,
        );
        return Ok(());
    }
    handle_responding(response_buf, stream).await
}

#[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send"), not(feature = "use_io_uring")))]
struct HotConnGuard {
    reqs: u32,
    is_hot: bool,
    worker_id: usize,
    has_worker: bool,
}

#[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send"), not(feature = "use_io_uring")))]
impl HotConnGuard {
    const HOT_THRESHOLD: u32 = 256;

    #[inline(always)]
    fn new() -> Self {
        match crate::server::local_dist::worker_id() {
            Some(worker_id) => Self {
                reqs: 0,
                is_hot: false,
                worker_id,
                has_worker: true,
            },
            None => Self {
                reqs: 0,
                is_hot: false,
                worker_id: 0,
                has_worker: false,
            },
        }
    }

    #[inline(always)]
    fn record_request(&mut self) {
        if !self.has_worker || self.is_hot {
            return;
        }
        self.reqs += 1;
        if self.reqs >= Self::HOT_THRESHOLD {
            self.is_hot = true;
            crate::server::local_dist::inc_hot(self.worker_id);
        }
    }

    #[inline(always)]
    fn should_offload(&self) -> bool {
        self.is_hot && crate::server::local_dist::hot_count(self.worker_id) > 1
    }
}

#[cfg(all(feature = "distribute_over_local", not(feature = "use_tokio_send"), not(feature = "use_io_uring")))]
impl Drop for HotConnGuard {
    #[inline(always)]
    fn drop(&mut self) {
        if self.is_hot {
            crate::server::local_dist::dec_hot(self.worker_id);
        }
    }
}

#[cfg(not(feature = "use_io_uring"))]
#[inline(always)]
fn bytes_contains_ignore_ascii_case(haystack: &[u8], needle_lower: &[u8]) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if haystack.len() < needle_lower.len() {
        return false;
    }
    haystack
        .windows(needle_lower.len())
        .any(|w| w.eq_ignore_ascii_case(needle_lower))
}

#[cfg(not(feature = "use_io_uring"))]
#[inline(always)]
fn shrink_if_bloated(buf: &mut BytesMut, max_cap: usize, default_cap: usize) {
    if buf.cap() > max_cap {
        *buf = BytesMut::with_capacity(default_cap);
    }
}

//
#[inline(always)]
pub (crate) fn reserve_buf(buffer: &mut BytesMut) {
    if buffer.is_empty() {
        buffer.reset();
        #[cfg(not(feature = "use_io_uring"))]
        {
            let conf = crate::server::get_server_config();
            shrink_if_bloated(
                buffer,
                conf.max_buffer_size_for_cache_reading_buffers
                    .max(conf.default_read_buffer_size),
                conf.default_read_buffer_size,
            );
        }
        return
    }

    let remaining = buffer.mut_len() ;
    const LIMIT:usize = 1024 * 1 ;
    if remaining > LIMIT { return }
    let rs = crate::server::get_server_config().default_read_buffer_size;
    buffer.reserve(  rs  );
}

#[derive(Debug)]
pub (crate) struct BodyReadingBuffer {
    #[cfg(feature = "use_io_uring")]
    buffer:BytesMut,
    #[cfg(not(feature = "use_io_uring"))]
    buffer:Option<BytesMut>,
    pub (crate ) bytes_red_by_buffer:usize,
    pub (crate ) extended_bytes:usize,
    pub (crate ) advanced_bytes:usize,
}


impl BodyReadingBuffer {
    #[cfg(not(feature = "use_io_uring"))]
    #[inline(always)]
    pub(crate) fn empty() -> Self {
        Self {
            buffer: None,
            bytes_red_by_buffer: 0,
            extended_bytes: 0,
            advanced_bytes: 0,
        }
    }

    #[cfg(not(feature = "use_io_uring"))]
    #[inline(always)]
    fn buf_mut(&mut self) -> &mut BytesMut {
        use crate::server::io::buf::{PooledBufferType as BufType, PooledWaterBuffer};
        self.buffer.get_or_insert_with(|| PooledWaterBuffer::new(BufType::Body).take_inner())
    }

    pub (crate) fn reserve(&mut self,len:usize){
        #[cfg(feature = "use_io_uring")]
        self.buffer.reserve(len);
        #[cfg(not(feature = "use_io_uring"))]
        self.buf_mut().reserve(len);
    }

    pub (crate) fn default_reserve(&mut self){
        let l =  (get_server_config().default_body_buffer_size/4)
            .max( 1024);
        self.reserve(l);
    }

    #[inline(always)]
    pub (crate) fn new(buffer:BytesMut)->Self{
        Self {
            #[cfg(feature = "use_io_uring")]
            buffer,
            #[cfg(not(feature = "use_io_uring"))]
            buffer: Some(buffer),
            bytes_red_by_buffer:0,
            extended_bytes:0,
            advanced_bytes:0
        }
    }


    #[inline(always)]
    pub (crate) fn clear(&mut self){
        #[cfg(feature = "use_io_uring")]
        self.buffer.clear();
        #[cfg(not(feature = "use_io_uring"))]
        if let Some(mut buf) = self.buffer.take() {
            use crate::server::io::buf::{PooledBufferType as BufType, PooledWaterBuffer};
            buf.clear();
            PooledWaterBuffer::recycle(buf, BufType::Body);
        }
        self.extended_bytes = 0;
        self.bytes_red_by_buffer = 0;
        self.advanced_bytes = 0;
    }

    #[inline(always)]
    pub (crate) fn extend_from_slice(&mut self,slice:&[u8]) {
        self.extended_bytes += slice.len();
        #[cfg(feature = "use_io_uring")]
        self.buffer.extend_from_slice(slice);
        #[cfg(not(feature = "use_io_uring"))]
        self.buf_mut().extend_from_slice(slice);
    }






    #[cfg(feature = "use_io_uring")]
    #[inline(always)]
    pub (crate) async fn read_buf(&mut self,stream:&mut HttpStream) ->  Result<usize,()>

    {
        let res = match  stream {
            #[cfg(all(feature = "support_tls",not(feature="use_io_uring")))]
            HttpStream::AsyncSecure(h) => {                h.read(&mut self.buffer)
            }
            HttpStream::Async(h) => {
                let (r,_) = h.read(unsafe{self.buffer.unsafe_clone()}).await;
                r
            }
        };
        if let Ok(s) = res {
            #[cfg(feature = "debugging")]
            {
                debug!("the red data from buffer is {} {:?} ",self.buffer.len(),String::from_utf8_lossy(&self.buffer))
            }
            self.bytes_red_by_buffer +=s;
            return Ok(s)
        }
        return Err(());
    }

    #[cfg(not(feature = "use_io_uring"))]
    #[inline(always)]
    pub (crate) async fn read_buf<Stream:AsyncRead + Unpin, >(&mut self,stream:&mut Stream) ->  tokio::io::Result<usize>
       {
        let buf = self.buf_mut();
        let res =  stream.read_buf(buf).await;
        if let Ok(s) = res {
            #[cfg(feature = "debugging")]
            {
                debug!("the red data from buffer is {} {} ", self.len(), String::from_utf8_lossy(self.chunk()))
            }
            self.bytes_red_by_buffer +=s;
        }
         res
    }


    #[cfg(not(feature = "use_io_uring"))]
    #[inline(always)]
    pub (crate) async fn read_len<Stream:AsyncRead + Unpin, >(&mut self,stream:&mut Stream,t:u64) ->  tokio::io::Result<usize>
       {
        let buf = self.buf_mut();
        let res =  stream.take(t).read_buf(buf).await;
        if let Ok(s) = res {
            #[cfg(feature = "debugging")]
            {
                debug!("the red data from buffer is {} {} ", self.len(), String::from_utf8_lossy(self.chunk()))
            }
            self.bytes_red_by_buffer +=s;
        }
         res
    }


}


#[cfg(not(feature = "use_io_uring"))]
async fn flush_and_shutdown_write(response_buffer: &mut BytesMut, stream: &mut HttpStream) {
    if !response_buffer.is_empty() {
        let _ = handle_responding_http_stream(response_buffer, stream).await;
    }
    match stream {
        #[cfg(feature = "support_tls")]
        HttpStream::AsyncSecure(s) => {
            let _ = s.shutdown().await;
        }
        HttpStream::Async(s) => {
            let _ = s.shutdown().await;
        }
    }
}


impl AsRef<[u8]> for  BodyReadingBuffer {
    #[inline(always)]
    fn as_ref(&self) -> &[u8] {
        #[cfg(feature = "use_io_uring")]
        { self.buffer.as_ref() }
        #[cfg(not(feature = "use_io_uring"))]
        { self.buffer.as_ref().map_or(&[], |b| b.as_ref()) }
    }
}

impl Deref for  BodyReadingBuffer {
    type Target = [u8];

    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        self.as_ref()
    }
}


impl Buf for BodyReadingBuffer {
    #[inline(always)]

    fn remaining(&self) -> usize {
        #[cfg(feature = "use_io_uring")]
        { self.buffer.remaining() }
        #[cfg(not(feature = "use_io_uring"))]
        { self.buffer.as_ref().map_or(0, |b| b.remaining()) }
    }

    #[inline(always)]

    fn chunk(&self) -> &[u8] {
        #[cfg(feature = "use_io_uring")]
        { self.buffer.chunk() }
        #[cfg(not(feature = "use_io_uring"))]
        { self.buffer.as_ref().map_or(&[], |b| b.chunk()) }
    }

    #[inline(always)]

    fn advance(&mut self, cnt: usize) {
        self.advanced_bytes +=cnt;
        #[cfg(feature = "use_io_uring")]
        self.buffer.advance(cnt);
        #[cfg(not(feature = "use_io_uring"))]
        if let Some(buf) = self.buffer.as_mut() {
            buf.advance(cnt);
        }
    }
}





