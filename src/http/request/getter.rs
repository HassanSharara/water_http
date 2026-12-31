use std::borrow::Cow;
use std::future::Future;
use bytes::Buf;
use h2::RecvStream;
use http::{ Request};
// use zstd::zstd_safe::WriteBuf;
use crate::http::request::{FormDataAll, IBody, BytesPuller, IBodyChunks, IncomingRequest, MultipartData, ParsingBodyMechanism, ParsingBodyResults, XWWWFormUrlEncoded, MultipartStreamHolder, H2StreamHolder, H1StreamHolder, StreamBytesPuller, H1BytesPuller, H2BytesPuller};
#[cfg(feature = "accept_transfer_chunked")]
use crate::http::request::BodyChunkedReader;
use crate::http::request::MultipartStreamHolder::H1;
use crate::http::status_code::HttpStatusCode;
use crate::server::connection::BodyReadingBuffer;
use crate::server::errors::{ServerError, WaterErrors};
use crate::server::{get_server_config, HttpStream};
use crate::util::split;

/// implementing get functions from incoming request
pub  trait  HttpGetterTrait <'a>{

     fn get_body(&'a mut self)->  impl Future<Output=ParsingBodyResults<'a>>;

      fn get_body_by_mechanism(&'a mut self,mechanism:ParsingBodyMechanism)->
        impl Future<Output=ParsingBodyResults<'a>>;
 }


/// for constructing get methods on http context
pub  struct Http1Getter<'a,'request,
const HEADER_SIZE:usize,
const PATH_QUERY_COUNT:usize
> {
    pub(crate)body_reading_buffer:&'a mut BodyReadingBuffer,
    pub(crate)left_bytes:&'a [u8],
    pub(crate)stream:&'a mut HttpStream,
    pub(crate)request:&'a IncomingRequest<'request,HEADER_SIZE,PATH_QUERY_COUNT>,
    #[cfg(feature = "accept_transfer_chunked")]
    pub (crate)to_advance_bytes:&'a mut  Option<usize>,
}

fn ct_is(content_type: &[u8], needle: &str) -> bool {
    content_type.len() >= needle.len()
        && content_type[..needle.len()].eq_ignore_ascii_case(needle.as_bytes())
}

impl <'a:'request,'request
    ,
    const HEADER_SIZE:usize,
    const PATH_QUERY_COUNT:usize
> Http1Getter<'a,'request,HEADER_SIZE,PATH_QUERY_COUNT> {

    #[inline]
   fn t_bytes_puller(&mut self,content_length:usize)->ParsingBodyResults<'_>{
        let puller = BytesPuller::new(
            StreamBytesPuller::H1(
                H1BytesPuller {
                    stream:self.stream,
                    reading_buffer:self.body_reading_buffer,
                    left_bytes:self.left_bytes
                }
            ),
            content_length
        );
         ParsingBodyResults::Chunked(
            IBodyChunks::Bytes(
                puller
            )
        )
    }

    /// getting full body if the body was using multipart form data content type during incoming request
    pub  async fn get_full_body_multipart_mechanism(& mut self,content_type:&[u8],content_length:&usize)
    -> Result<FormDataAll,WaterErrors<'_>>{
        let split = split(content_type,b"boundary=");
        if let Some(boundary) = split.last() {
            if !boundary.is_empty() {
                let mut data = MultipartData::new(
                    H1(
                        H1StreamHolder {
                            stream:self.stream,
                            left_bytes:&self.left_bytes[..*content_length]
                        }
                    ),
                    self.body_reading_buffer,

                    String::from_utf8_lossy(boundary),
                    *content_length
                );
                let mut fields= FormDataAll::new();
                if let Ok(_) = data.on_field_detected(
                    |field,data,_is_last|    {
                        fields
                            .push(
                                field
                                ,
                                data
                            );
                        Ok(None)
                    }
                ).await {
                    return  Ok(fields)
                }
                return Err(WaterErrors::Http(
                    HttpStatusCode::INTERNAL_SERVER_ERROR
                ))

            }
        }

        return Err(WaterErrors::Http(
            HttpStatusCode::BAD_REQUEST
        ))
    }

    #[cfg(feature = "accept_transfer_chunked")]

    pub (crate) async fn get_body_as_chunked_transferred(&'a mut self)->ParsingBodyResults<'a>{

        let holder  = H1(
            H1StreamHolder{
                stream:self.stream,
                left_bytes:self.left_bytes
            }
        );
        let r = BodyChunkedReader::new(
            holder,
            self.body_reading_buffer,
            #[cfg(feature = "accept_transfer_chunked")]
            self.to_advance_bytes
        );
        ParsingBodyResults::Chunked(
            IBodyChunks::Chunked(
                r
            )
        )
    }
    #[inline]
    pub (crate) async fn get_chunked_body_multipart(&'a mut self,content_type:&'a [u8],content_length:&usize)
    ->ParsingBodyResults<'a>{

            if let Some(boundary) = split(content_type,b"boundary=").last() {
                let  data = MultipartData::new(
                    H1(H1StreamHolder {
                        stream:self.stream,
                        left_bytes:&self.left_bytes[..(*content_length).min(self.left_bytes.len())]
                    }),
                    self.body_reading_buffer,
                    String::from_utf8_lossy(boundary),
                    *content_length
                );
                return ParsingBodyResults::Chunked(
                    IBodyChunks::FormData(
                        data
                    )
                )
            }

         ParsingBodyResults::Err(
            WaterErrors::Http(
                HttpStatusCode::BAD_REQUEST
            )
        )
    }

    #[inline]
    pub (crate) async fn get_xxx_ff(&'a mut self,content_length:&usize)
    -> ParsingBodyResults<'a> {
        
        let left_bytes_length = self.left_bytes.len();
        if left_bytes_length >= *content_length {
            let data = XWWWFormUrlEncoded::new(&self.left_bytes[..*content_length]);
            return ParsingBodyResults::FullBody(IBody::XWWWFormUrlEncoded(data));
        }
        let remaining = *content_length - left_bytes_length;
        let mut rem = remaining;

        self.body_reading_buffer.extend_from_slice(self.left_bytes);

        #[cfg(feature = "debugging")]
        {
            tracing::debug!("body reading buffer now is {:?}",String::from_utf8_lossy(self.body_reading_buffer.chunk()));
        }
        while rem > 0 {
            self.body_reading_buffer.reserve(rem.min(
                (get_server_config().default_body_buffer_size/2)
                    .max( 1024)
            ));

            match self.body_reading_buffer.read_buf(self.stream).await {
                Ok(s) => {
                    #[cfg(feature = "debugging")]
                    {
                        tracing::debug!("[xxx-form-data-field] Reader : we road {:?}",String::from_utf8_lossy(&self.body_reading_buffer[..s]));
                    }
                    if s == 0 && rem > 0 {
                        return ParsingBodyResults::Err(
                            WaterErrors::Http(HttpStatusCode::BAD_REQUEST)
                        )
                    }
                    rem -= rem.min(s);
                }
                Err(_) => {
                    return ParsingBodyResults::Err(
                        WaterErrors::Server(
                            ServerError::HANDLING_INCOMING_BODY_ERROR
                        )
                    )
                }
            }

        }
        let data = &self.body_reading_buffer[..remaining+left_bytes_length];
        let data = XWWWFormUrlEncoded::new(
           data
        );
         ParsingBodyResults::FullBody(
            IBody::XWWWFormUrlEncoded(data)
        )
    }
}



impl <'a:'request,'request
    ,
    const HEADER_SIZE:usize,
    const PATH_QUERY_COUNT:usize
>  HttpGetterTrait<'a> for Http1Getter<'a,'request,HEADER_SIZE,PATH_QUERY_COUNT> {
    async fn get_body(&'a mut self) ->ParsingBodyResults<'a>{
        self.get_body_by_mechanism(ParsingBodyMechanism::Default).await
    }



    async fn get_body_by_mechanism(&'a mut self,mechanism: ParsingBodyMechanism)->ParsingBodyResults<'a>{
        let content_length = self.request.content_length();
        if let Some( content_length) = content_length {
            // if *content_length > get_server_config().max_request_size {
            //     return ParsingBodyResults::Err(WaterErrors::Http(
            //         HttpStatusCode::INSUFFICIENT_STORAGE
            //     ))
            // }
            let body_should_handled_as_chunks = self.left_bytes.len() < *content_length;
            #[cfg(feature = "debugging")]{
                tracing::debug!("[Body_Should Handled as Chunks] : {}",body_should_handled_as_chunks );
            }
            if body_should_handled_as_chunks {
                match mechanism {
                    ParsingBodyMechanism::Default => {
                        let content_type = self.request.headers()
                            .get_as_bytes("Content-Type");

                        if let Some(content_type) = content_type {
                            return match content_type {
                                b"multipart/form-data" => {
                                    self.get_chunked_body_multipart(
                                        content_type,
                                        &content_length
                                    ).await
                                }
                                b"application/x-www-form-urlencoded" => {
                                    self.get_xxx_ff(
                                        &content_length
                                    ).await
                                }
                                _ => {
                                   return  self.t_bytes_puller(
                                       *content_length
                                   );
                                }
                            }
                        }
                    }
                    ParsingBodyMechanism::JustBytes => {
                        return  self.t_bytes_puller(
                            *content_length
                        );
                    }
                    ParsingBodyMechanism::FormData => {
                        let content_type = self.request.headers()
                            .get_as_bytes("Content-Type");
                           if let Some(content_type) = content_type {
                            return self.get_chunked_body_multipart(
                                content_type,
                                content_length
                            ).await
                        }
                    }
                    ParsingBodyMechanism::XWWWFormData => {
                        return self.get_xxx_ff(
                                                content_length
                        ).await
                    }
                    #[cfg(feature = "accept_transfer_chunked")]
                    ParsingBodyMechanism::ChunkedTransferEncoding => {
                        return self.get_body_as_chunked_transferred().await
                    }


                }
            }
            else {
                #[cfg(feature = "debugging")]
                {
                }
                return match mechanism {
                    ParsingBodyMechanism::Default => {
                        #[cfg(feature = "debugging")]
                        {
                            tracing::debug!("mechanism is Default");
                        }
                        match self.request.headers()
                            .get_as_bytes("Content-Type") {
                            None => { ParsingBodyResults::Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST)) }
                            Some(content_type) => {
                                // let lower_case = String::from_utf8_lossy(content_type).to_lowercase();
                                if ct_is(content_type,"application/x-www-form-urlencoded") {
                                    let data = &self.left_bytes[..*content_length];
                                    let x_fields = XWWWFormUrlEncoded::new(data);
                                    return ParsingBodyResults::FullBody(
                                        IBody::XWWWFormUrlEncoded(
                                            x_fields
                                        )
                                    )
                                }
                                else if ct_is(content_type,"multipart/form-data") {
                                    return self.get_chunked_body_multipart(
                                        content_type,
                                        &content_length
                                    ).await;
                                }
                                ParsingBodyResults::FullBody(
                                    IBody::Bytes(
                                        &self.left_bytes[..*content_length]
                                    )
                                )
                            }
                        }
                    }
                    ParsingBodyMechanism::JustBytes => {
                        #[cfg(feature = "debugging")]
                        {
                            tracing::debug!("full body is {:?}",String::from_utf8_lossy(&self.left_bytes[..*content_length]));
                        }
                        ParsingBodyResults::FullBody(
                            IBody::Bytes(
                                &self.left_bytes[..*content_length]
                            )
                        )
                    }
                    ParsingBodyMechanism::FormData => {
                        let content_type = self.request.headers()
                            .get_as_bytes("Content-Type");
                        if let Some(content_type) = content_type {
                            return self.get_chunked_body_multipart(
                                content_type,
                                content_length
                            ).await
                        }
                        ParsingBodyResults::Err(
                            WaterErrors::Http(HttpStatusCode::BAD_REQUEST)
                        )
                    }
                    ParsingBodyMechanism::XWWWFormData => {
                        let data = &self.left_bytes[..*content_length];
                        let x_fields = XWWWFormUrlEncoded::new(data);
                        ParsingBodyResults::FullBody(
                            IBody::XWWWFormUrlEncoded(
                                x_fields
                            )
                        )
                    }
                    #[cfg(feature = "accept_transfer_chunked")]

                    ParsingBodyMechanism::ChunkedTransferEncoding => {
                        self.get_body_as_chunked_transferred().await
                    }
                };
            }
        }
        #[cfg(feature = "accept_transfer_chunked")]

        if let Some(transfer_encoding) = self.request.headers()
            .get_as_str("Transfer-Encoding") {
            if transfer_encoding.to_lowercase() == "chunked" {
                return self.get_body_as_chunked_transferred().await
            }
        }

        if let Some(_) = self.request.headers().get("content-type") {
            return  ParsingBodyResults::Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST));
        }
         ParsingBodyResults::None
    }


}








/// 	for constructing get methods on http context by h2 protocol
pub  struct Http2Getter<'a> {
    pub(crate)batch:&'a mut Request<RecvStream>,
    pub(crate)content_length:usize,
    pub(crate)reading_buffer:&'a mut BodyReadingBuffer,
    #[cfg(feature = "accept_transfer_chunked")]
    pub(crate)to_advance:&'a mut Option<usize>
}
impl<'a>   Http2Getter<'a> {

    pub (crate) async fn get_body_as_multipart
    (&'a mut self,
                                               boundary:Cow<'a,str>)
    ->ParsingBodyResults<'a>

    {

        let data = MultipartData::<'a>::new(
            MultipartStreamHolder::H2(
                H2StreamHolder {
                    batch: self.batch
                }
            ),
            self.reading_buffer,
            boundary,
            self.content_length
        );
        ParsingBodyResults::Chunked(IBodyChunks::FormData(data))
    }



    /// getting full body if the body was using multipart form data content type during incoming request
    pub   async fn get_full_body_multipart_mechanism(& mut self,content_type:&[u8])
                                                    -> Result<FormDataAll,WaterErrors<'_>>{
        let split = split(content_type,b"boundary=");
        if let Some(boundary) = split.last() {
            if !boundary.is_empty() {
                let mut data = MultipartData::new(
                    MultipartStreamHolder::H2(
                        H2StreamHolder {
                           batch: self.batch
                        }
                    ),
                    self.reading_buffer,

                    String::from_utf8_lossy(boundary),
                    self.content_length
                );
                let mut fields= FormDataAll::new();
                if let Ok(_) = data.on_field_detected(
                    |field,data,_is_last|    {
                        fields
                            .push(
                                field
                                ,
                                data
                            );
                        Ok(None)
                    }
                ).await {
                    return  Ok(fields)
                } else {}
                return Err(WaterErrors::Http(
                    HttpStatusCode::INTERNAL_SERVER_ERROR
                ))

            }
        }

        return Err(WaterErrors::Http(
            HttpStatusCode::BAD_REQUEST
        ))
    }

    pub (crate) async fn get_body_as_bytes
    (&'a mut self)->ParsingBodyResults<'a>{
        if self.content_length == 0 { return ParsingBodyResults::Err(
            WaterErrors::Http(HttpStatusCode::BAD_REQUEST)
        )}
        let puller = BytesPuller::new(
            StreamBytesPuller::H2(
                H2BytesPuller{
                    batch:self.batch,

                },
            ),
            self.content_length
        );
        return ParsingBodyResults::Chunked(IBodyChunks::Bytes(puller))
    }

    pub (crate) async fn get_body_as_xww
    (&'a mut self)->ParsingBodyResults<'a>{
        let mut remaining = self.content_length;
        let  body_mut = self.batch.body_mut();
        self.reading_buffer.clear();


        let err : ParsingBodyResults<'_>= ParsingBodyResults::Err(
            WaterErrors::Server(
                ServerError::HANDLING_INCOMING_BODY_ERROR
            )
        );

        while remaining > 0 {

            let data = body_mut.data().await;
            match data {
                None => { break }
                Some(data) => {
                    match data {
                        Ok(data) => {
                            self.reading_buffer.extend_from_slice(data.as_ref());
                            remaining-=data.len();
                            continue;
                        }
                        Err(_) => {
                            return err
                        }
                    }
                }
            }
        }
        return ParsingBodyResults::FullBody(
            IBody::XWWWFormUrlEncoded(
                XWWWFormUrlEncoded::new(
                    self.reading_buffer.chunk()
                )
            )
        )

    }

    #[cfg(feature = "accept_transfer_chunked")]

    pub (crate) async fn get_body_as_chunked_transferred(&'a mut self)->ParsingBodyResults<'a>{

        let holder  = MultipartStreamHolder::H2(
            H2StreamHolder{
                batch:self.batch
            }
        );
        let r = BodyChunkedReader::new(
            holder,
            self.reading_buffer,
            #[cfg(feature = "accept_transfer_chunked")]
            self.to_advance
        );
        ParsingBodyResults::Chunked(
            IBodyChunks::Chunked(
                r
            )
        )
    }
}
impl<'a> HttpGetterTrait<'a> for Http2Getter<'a> {

    /// getting body by default mechanism
    async fn get_body(&'a mut self) ->ParsingBodyResults<'a>{
        self.get_body_by_mechanism(ParsingBodyMechanism::Default).await
    }

    /// getting body by custom mechanism
    async fn get_body_by_mechanism(&'a mut self,mechanism: ParsingBodyMechanism)->ParsingBodyResults<'a> {

        let request_err = ParsingBodyResults::Err(WaterErrors::Http(HttpStatusCode::BAD_REQUEST));
        match mechanism {

            ParsingBodyMechanism::Default => {
                // preparing content type
                let content_type =
                  match self.batch.headers().get("Content-Type") {
                      None => {
                          return  request_err
                      }
                      Some(data) => {
                         String::from_utf8_lossy(data.as_ref())
                      }
                  };



                   if content_type.contains( "multipart/form-data" ) {

                       let boundary = match content_type.split("boundary=").last() {
                           None => {
                               return ParsingBodyResults::Err(
                                   WaterErrors::Http(HttpStatusCode::BAD_REQUEST)
                               )
                           }
                           Some(data) => match content_type {
                               // SAFETY: `self.batch.headers()` is immutable for `'a` while `H2StreamHolder`
                               // only reads from the `RecvStream` body.
                               Cow::Borrowed(_) => Cow::Borrowed(unsafe { &*(data as *const str) }),
                               Cow::Owned(_) => Cow::Owned(data.to_owned()),
                           },
                       };
                       return self.get_body_as_multipart(boundary).await;
                   }
                   else if content_type.contains("application/x-www-form-urlencoded"){
                       return self.get_body_as_xww().await;
                   }
                   self.get_body_as_bytes().await
               }
            ParsingBodyMechanism::JustBytes => {
                return self.get_body_as_bytes().await;
            }
            ParsingBodyMechanism::FormData => {
                let boundary: Cow<'a, str> =
                    match self.batch.headers().get("Content-Type") {
                        None => {
                            return request_err
                        }
                        Some(data) => {
                            let string = data.to_str().unwrap_or("");
                            match string.split("boundary=").last() {
                                None => { return request_err }
                                Some(b) => {
                                    // SAFETY: `self.batch.headers()` is immutable for `'a` while
                                    // `H2StreamHolder` only reads from the `RecvStream` body.
                                    Cow::Borrowed(unsafe { &*(b as *const str) })
                                }
                            }
                        }
                    };

                return self.get_body_as_multipart(boundary).await;
            }
            ParsingBodyMechanism::XWWWFormData => {
                return self.get_body_as_xww().await;
            }
            #[cfg(feature = "accept_transfer_chunked")]

            ParsingBodyMechanism::ChunkedTransferEncoding => {
                self.get_body_as_chunked_transferred().await
            }
        }
    }
}



/// Http Getter for getting data from incoming request and request queries
/// also headers values
pub enum HttpGetter<'a,'request,const HEADERS:usize,const QS:usize> {
    H1(Http1Getter<'a,'request,HEADERS,QS>),
    H2(Http2Getter<'a>)
}




impl <
    'a:'request,'request,
    const HEADER_SIZE:usize,
    const PATH_QUERY_COUNT:usize
>  HttpGetterTrait<'a> for HttpGetter<'a,'request,HEADER_SIZE,PATH_QUERY_COUNT> {
    async fn get_body(&'a mut self) -> ParsingBodyResults<'a,> {
        match self {
            HttpGetter::H1(h1) => {h1.get_body().await}
            HttpGetter::H2(h2) => {h2.get_body().await}
        }
    }

    async fn get_body_by_mechanism(&'a mut self, mechanism: ParsingBodyMechanism) -> ParsingBodyResults<'a,> {
        match self {
            HttpGetter::H1(h1) => {h1.get_body_by_mechanism(mechanism).await}
            HttpGetter::H2(h2) => {h2.get_body_by_mechanism(mechanism).await}
        }
    }
}


