
use bytes::Buf;
use h2::RecvStream;
use http::Request;
use crate::server::connection::{BodyReadingBuffer};
use crate::server::errors::{ServerError, WaterErrors};
use crate::server::{get_server_config, HttpStream};

pub (crate) enum StreamBytesPuller<'a> {
    H1(H1BytesPuller<'a>),
    H2(H2BytesPuller<'a>)
}
pub (crate) struct H1BytesPuller<'a> {
    pub(crate)stream:&'a mut HttpStream,
    pub(crate)reading_buffer:&'a mut BodyReadingBuffer,
    pub(crate) left_bytes:&'a [u8]
}
#[derive(Debug)]
pub (crate) struct  H2BytesPuller<'a>{
    pub(crate)batch:&'a mut Request<RecvStream>,
}

/// struct for handling  body bytes as chunks with very efficient way
 pub struct BytesPuller<'a >{
       puller:StreamBytesPuller<'a>,
       content_length:usize,
 }


impl <'a> BytesPuller <'a> {



    pub (crate) fn new(
        puller:StreamBytesPuller<'a>,
        content_length:usize)->BytesPuller<'a>{
        BytesPuller {
            puller,
            content_length
        }
    }

    /// reading each chunk seperated and parsed to [FnMut] Closure
    pub async fn on_chunk(&mut self,mut callback:impl FnMut(&[u8])-> Result<(),()> )
    ->Result<(),WaterErrors<'_>>{
        let content_length = self.content_length;

        match &mut self.puller {
            StreamBytesPuller::H1(h1) => {
                let left_bytes = h1.left_bytes;
                let err= Err(WaterErrors::Server(
                    ServerError::HANDLING_INCOMING_BODY_ERROR
                ));

                #[cfg(feature = "debugging")]
                {
                    tracing::debug!("[BytesPuller]: Content-Length: {content_length} while left bytes {}",left_bytes.len());
                }
                if content_length <= left_bytes.len() {
                    let data = &left_bytes[..content_length];
                    if let Err(_) = callback(data) {
                        return  err
                    }
                     Ok(())
                } else {
                    let mut remaining = content_length;
                    #[cfg(feature = "debugging")]
                    {
                        tracing::debug!("callback on left bytes len {}",left_bytes.len());
                    }
                    if let Err(_) = callback(left_bytes) {
                        return  err
                    }

                    remaining-=left_bytes.len();
                    #[cfg(feature = "debugging")]
                    {
                        tracing::debug!("remaining is {remaining}");
                    }
                    // loop {
                    //     if remaining == 0 {
                    //         return  Ok(())
                    //     }
                    //     h1.reading_buffer.reserve(remaining.min(
                    //         get_server_config().default_body_buffer_size
                    //     ));
                    //
                    //     if h1.reading_buffer.read_buf(h1.stream).await.is_err() {
                    //         #[cfg(feature = "debugging")]
                    //         {
                    //             tracing::error!("calling from reading buffer has error");
                    //         }
                    //         return  err}
                    //
                    //     let data = h1.reading_buffer.chunk();
                    //     #[cfg(feature = "debugging")]
                    //     {
                    //         tracing::info!("the red data from bytes puller is {} {:?}",
                    //           data.len(),
                    //             String::from_utf8_lossy(data)
                    //         );
                    //     }
                    //     let to_index = content_length.min(data.len());
                    //
                    //     if callback(&data[..to_index]).is_err() { return  err}
                    //
                    //     remaining-=remaining.min(data.len());
                    //     #[cfg(feature = "debugging")]
                    //     {
                    //         tracing::info!("remaining is {remaining}");
                    //     }
                    //     continue;
                    // }


                    // new version by me
                    loop {
                        if remaining == 0 {
                            return  Ok(())
                        }
                        h1.reading_buffer.reserve(remaining.min(
                            get_server_config().default_body_buffer_size
                        ));

                        if h1.reading_buffer.read_buf(h1.stream).await.is_err() {
                            #[cfg(feature = "debugging")]
                            {
                                tracing::error!("calling from reading buffer has error");
                            }
                            return  err
                        }
                        match h1.reading_buffer.read_buf(h1.stream).await {
                            Ok(0) | Err(_) => {
                                return err
                            }
                            _ => {}
                        }

                        let data = h1.reading_buffer.chunk();
                        #[cfg(feature = "debugging")]
                        {
                            tracing::info!("the red data from bytes puller is {} {:?}",
                              data.len(),
                                String::from_utf8_lossy(data)
                            );
                        }
                        let to_index = remaining.min(data.len());
                        if callback(&data[..to_index]).is_err() { return err }
                        remaining-=remaining.min(data.len());
                        h1.reading_buffer.advance(to_index);
                        #[cfg(feature = "debugging")]
                        {
                            tracing::info!("remaining is {remaining}");
                        }
                        continue;
                    }

                    // let mut remaining = content_length;
                    // if callback(left_bytes).is_err() { return err }
                    // remaining -= left_bytes.len();
                    //
                    // let mut seen = h1.reading_buffer.len();
                    // while remaining > 0 {
                    //     h1.reading_buffer.reserve(remaining.min(get_server_config()
                    //         .default_body_buffer_size));
                    //     match h1.reading_buffer.read_buf(h1.stream).await {
                    //         Ok(0) | Err(_) => return err,
                    //         Ok(_) => {}
                    //     }
                    //     let data = h1.reading_buffer.chunk();
                    //     let take = remaining.min(data.len() - seen); // only the new bytes, capped
                    //     if callback(&data[seen..seen + take]).is_err() { return err }
                    //     remaining -= take;
                    //     seen = data.len();
                    // }
                    //  Ok(())
                }
            }
            StreamBytesPuller::H2(h2) => {
                let mut remaining = self.content_length;
                let body_mut = h2.batch.body_mut();
                let err = Err(
                    WaterErrors::Server(
                        ServerError::HANDLING_INCOMING_BODY_ERROR
                    )
                );

                while remaining > 0 {
                    let data = body_mut.data().await;
                    match data {
                        None => {
                            // Stream ended but we still expected more bytes!
                            return err;
                        }
                        Some(data_result) => {
                            match data_result {
                                Ok(data) => {
                                    let chunk_bytes = data.as_ref();

                                    // Protect against client sending more data than Content-Length
                                    let to_consume = remaining.min(chunk_bytes.len());
                                    if to_consume == 0 {
                                        break;
                                    }

                                    if callback(&chunk_bytes[..to_consume]).is_err() {
                                        return err;
                                    }

                                    remaining -= to_consume;
                                }
                                Err(_) => {
                                    return err;
                                }
                            }
                        }
                    }
                }

                // If remaining is 0, we got everything perfectly.
                if remaining == 0 {
                     Ok(())
                } else {
                     err
                }
            }
        }


    }

}