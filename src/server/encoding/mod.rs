// #![cfg(feature = "auto_encode_response")]

#[cfg(any(feature = "auto_encode_response",feature = "encode_files"))]
use std::borrow::Cow;
use std::future::Future;
use std::io::{Read};
#[cfg(any(feature = "auto_encode_response",feature = "encode_files"))]
use std::io::Write;
use std::pin::Pin;
#[cfg(any(feature = "auto_encode_response",feature = "encode_files"))]

use flate2::write::{GzEncoder,DeflateEncoder};
/// for providing encoding configurations for response data
#[derive(Debug)]
pub struct EncodingConfigurations {
    pub  logic:EncodingLogic,
    /// - this framework support encoding with all encoding algorithms
    /// ['zstd,Gzip,Deflate,Brotli'] so the response will be compressed with one of these
    /// algorithms depending on the threshold of the data you need to send
    /// so the default value is 4000000 which is approximately [4 MB ]
    /// so if your server is very close to your clients leave this value as default but
    /// if your server is a little far from your client then try to decrease this threshold
    /// to get the best response latency
    /// also notice that when you send a custom headers you should implement this encoding manually
    pub threshold_for_encoding_response:usize,

}
#[cfg(any(feature = "auto_encode_response",feature = "encode_files"))]
impl EncodingConfigurations {

    #[cfg(not(feature = "encode_files"))]
    #[inline]
    pub (crate) fn is_not_none(&self)->bool {self.logic.is_not_none()}

    /// creating new [EncodingConfigurations] with default values
    /// logic : [EncodingLogic::None]
    /// threshold: 4_000_000
    pub fn default()->Self{
        EncodingConfigurations {
            logic:EncodingLogic::None,
            threshold_for_encoding_response:4_000_000
        }
    }


    /// for setting new logic [EncodingLogic]
    pub fn set_logic(&mut self,logic:EncodingLogic){
        self.logic = logic;
    }


    /// for setting new threshold
    pub fn set_threshold(&mut self,max:usize){
        self.threshold_for_encoding_response = max;
    }


    pub (crate) async fn encode(&self,accept_encoding:Cow<'_, str>,data:&[u8])->
                                                                              Option<EncodedData> {
        let accept_encoding = accept_encoding.to_lowercase();
        match self.logic {
            EncodingLogic::All => {return self.default_encode(accept_encoding,data).await}
            EncodingLogic::Default => {return self.default_encode(accept_encoding,data).await}
            EncodingLogic::Zstd => {
                if accept_encoding.contains("zstd") {
                    let data = zstd_encode(data);
                    if let Some(data) = data {
                        return Some(
                            EncodedData::new(
                                EncodingLogic::Zstd,
                                data
                            )
                        )
                    }
                }
            }
            EncodingLogic::Brotli => {
                if accept_encoding.contains("br") {
                    let data = brotli_encode(data);
                    if let Some(data) = data {
                        return Some(
                            EncodedData::new(
                                EncodingLogic::Brotli,
                                data
                            )
                        )
                    }
                }
            }
            EncodingLogic::Gzip => {
                if accept_encoding.contains("gzip") {
                    let data = gzip_encode(data);
                    if let Some(data) = data {
                        return Some(
                            EncodedData::new(
                                EncodingLogic::Gzip,
                                data
                            )
                        )
                    }
                }
            }
            EncodingLogic::Deflate => {
                if accept_encoding.contains("deflate") {
                    let data = deflate_encode(data);
                    if let Some(data) = data {
                        return Some(
                            EncodedData::new(
                                EncodingLogic::Default,
                                data
                            )
                        )
                    }
                }
            }
            EncodingLogic::Lz4 => {
                if accept_encoding.contains("lz4") {
                    let data = lz4_encode(data);
                    if let Some(data) = data {
                        return Some(
                            EncodedData::new(
                                EncodingLogic::Lz4,
                                data
                            )
                        )
                    }
                }
            }
            EncodingLogic::Bzip2 => {
                if accept_encoding.contains("bzip2") {
                    let data = b2zip_encode(data);
                    if let Some(data) = data {
                        return Some(
                            EncodedData::new(
                                EncodingLogic::Bzip2,
                                data
                            )
                        )
                    }
                }
            }
            EncodingLogic::Snappy => {
                if accept_encoding.contains("snappy") {
                    let data = b2zip_encode(data);
                    if let Some(data) = data {
                        return Some(
                            EncodedData::new(
                                EncodingLogic::Snappy,
                                data
                            )
                        )
                    }
                }
            }
            EncodingLogic::None => {return None}
            EncodingLogic::Custom(callback) => {
                if let Ok(res) = callback(&accept_encoding,data).await {
                    return Some(res)
                }
                return None;
            }
        }
        None
    }
    pub (crate) async fn default_encode(&self,accept_encoding:String,data:&[u8])->Option<EncodedData>{
        let logic = match Self::pick_best_encoding(&accept_encoding) {
            Some(d)=>{d}
            _ => { return None}
        };
         match logic {
            EncodingLogic::Zstd => {
                if accept_encoding.contains("zstd") {
                    let data = zstd_encode(data);
                    if let Some(data) = data {
                        return Some(
                            EncodedData::new(
                                EncodingLogic::Zstd,
                                data
                            )
                        )
                    }
                }
            }
            EncodingLogic::Brotli => {
                if accept_encoding.contains("br") {
                    let data = brotli_encode(data);
                    if let Some(data) = data {
                        return Some(
                            EncodedData::new(
                                EncodingLogic::Brotli,
                                data
                            )
                        )
                    }
                }
            }
            EncodingLogic::Gzip => {
                if accept_encoding.contains("gzip") {
                    let data = gzip_encode(data);
                    if let Some(data) = data {
                        return Some(
                            EncodedData::new(
                                EncodingLogic::Gzip,
                                data
                            )
                        )
                    }
                }
            }
            EncodingLogic::Deflate => {
                if accept_encoding.contains("deflate") {
                    let data = deflate_encode(data);
                    if let Some(data) = data {
                        return Some(
                            EncodedData::new(
                                EncodingLogic::Deflate,
                                data
                            )
                        )
                    }
                }
            }
            EncodingLogic::Lz4 => {
                if accept_encoding.contains("lz4") {
                    let data = lz4_encode(data);
                    if let Some(data) = data {
                        return Some(
                            EncodedData::new(
                                EncodingLogic::Lz4,
                                data
                            )
                        )
                    }
                }
            }
            EncodingLogic::Bzip2 => {
                if accept_encoding.contains("bzip2") {
                    let data = b2zip_encode(data);
                    if let Some(data) = data {
                        return Some(
                            EncodedData::new(
                                EncodingLogic::Bzip2,
                                data
                            )
                        )
                    }
                }
            }
            EncodingLogic::Snappy => {
                if accept_encoding.contains("snappy") {
                    let data = snappy_encode(data);
                    if let Some(data) = data {
                        return Some(
                            EncodedData::new(
                                EncodingLogic::Snappy,
                                data
                            )
                        )
                    }
                }
            }
            _ => {}

        }
        None
    }
    fn pick_best_encoding(header: &str) -> Option<EncodingLogic> {
        let supported_encodings = vec!["br", "zstd", "gzip", "deflate", "lz4", "bzip2", "snappy"];
        for encoding in supported_encodings {
            if header.contains(encoding) {
                return match encoding {
                    "br" => Some(EncodingLogic::Brotli),
                    "zstd" => Some(EncodingLogic::Zstd),
                    "gzip" => Some(EncodingLogic::Gzip),
                    "deflate" => Some(EncodingLogic::Deflate),
                    "lz4" => Some(EncodingLogic::Lz4),
                    "bzip2" => Some(EncodingLogic::Bzip2),
                    "snappy" => Some(EncodingLogic::Snappy),
                    _ => None,
                };
            }
        }
        None
    }

}

/// for encoding configurations
#[derive(Debug)]
pub enum EncodingLogic{
    /// to support all encoding algorithms
    All,
    /// works as well as [`EncodingLogic::All`] option
    Default,
    /// for providing zstd encoding only
    Zstd,
    /// for providing brotli encoding only
    Brotli,
    /// for providing gzip encoding only
    Gzip,
    /// for providing deflate encoding only
    Deflate,
    /// for providing Snappy encoding only
    Snappy,
    /// for providing Bzip2 encoding only
    Bzip2,
    /// for providing Lz4 encoding only
    Lz4,
    /// to never encode response
    None,
    /// when custom creating encoding logic
    Custom(fn (&str,&[u8])->CustomEncodingFuture)
}

#[cfg(feature = "use_tokio_send")]
pub type CustomEncodingFuture = Pin<Box<dyn Future<Output=Result<EncodedData,()>> + Send>>;
#[cfg(not(feature = "use_tokio_send"))]
pub type CustomEncodingFuture = Pin<Box<dyn Future<Output=Result<EncodedData,()>>>>;

#[cfg(any(feature = "auto_encode_response",feature = "encode_files"))]

impl EncodingLogic {

    #[cfg(not(feature = "encode_files"))]
    #[inline]
    pub (crate) fn is_not_none(&self)->bool{
        if let EncodingLogic::None = self {return false}
          true
    }


    pub (crate) fn content_encoding(&self)->Option<&str>{
        match self {

            EncodingLogic::Zstd => {Some("zstd")}
            EncodingLogic::Brotli => {Some("br")}
            EncodingLogic::Gzip => {Some("gzip")}
            EncodingLogic::Deflate => {Some("deflate")}
            EncodingLogic::Snappy => {Some("snappy")}
            EncodingLogic::Bzip2 => {Some("bzip2")}
            EncodingLogic::Lz4 => {Some("lz4")}
            _ =>{None}
        }

    }

}


/// for providing encoding generic use cases
pub struct EncodedData {
    pub logic:String,
    pub data:Vec<u8>
}

#[cfg(any(feature = "auto_encode_response",feature = "encode_files"))]

impl EncodedData {

    pub (crate) fn new(logic:EncodingLogic,data:Vec<u8>)->Self{
        Self {
            logic:logic.content_encoding().unwrap_or("").to_owned(),
            data
        }
    }
}
#[cfg(any(feature = "auto_encode_response",feature = "encode_files"))]

unsafe impl  Send for EncodedData {}
#[cfg(any(feature = "auto_encode_response",feature = "encode_files"))]

unsafe impl Send for EncodingLogic {}
#[cfg(any(feature = "auto_encode_response",feature = "encode_files"))]
unsafe impl Send for EncodingConfigurations {}


#[cfg(any(feature = "auto_encode_response",feature = "encode_files"))]

fn gzip_encode(data:&[u8])->Option<Vec<u8>>{
    let mut encoder = GzEncoder::new(Vec::new(),flate2::Compression::best());
    if encoder.write_all(data).is_err() {return  None;}
    if let Ok(res) = encoder.finish() { return  Some(res)}
    None
}
#[cfg(any(feature = "auto_encode_response",feature = "encode_files"))]

fn deflate_encode(data:&[u8])->Option<Vec<u8>>{
    let mut encoder = DeflateEncoder::new(Vec::new(),flate2::Compression::best());
    if encoder.write_all(data).is_err() {return  None;}
    if let Ok(res) = encoder.finish() { return  Some(res)}
    None
}
#[cfg(any(feature = "auto_encode_response",feature = "encode_files"))]

fn zstd_encode(data:&[u8])->Option<Vec<u8>>{
    let mut encoder =
    match  zstd::stream::Encoder::new(Vec::new(),3) {
        Ok(r) => {r}
        Err(_) => { return None}
    };
    if encoder.write_all(data).is_err() {return  None}
    if let Ok(res) = encoder.finish() {
        return Some(res)
    }
    None
}
#[cfg(any(feature = "auto_encode_response",feature = "encode_files"))]

fn brotli_encode(data:&[u8])->Option<Vec<u8>>{
    let mut encoder = brotli::CompressorWriter::new(Vec::new(), 4096, 5, 22);
    if encoder.write_all(data).is_err() {return None}
    Some(encoder.into_inner())
 }
#[cfg(any(feature = "auto_encode_response",feature = "encode_files"))]

fn snappy_encode(data:&[u8])->Option<Vec<u8>> {
    let mut encoder = snap::write::FrameEncoder::new(Vec::new());
    if encoder.write_all(data).is_err() { return None}
    if let Ok(res) = encoder.into_inner() {
        return Some(res)
    }
    return None;
}
#[cfg(any(feature = "auto_encode_response",feature = "encode_files"))]

fn lz4_encode(data: &[u8]) -> Option<Vec<u8>> {
    let mut encoder = lz4::EncoderBuilder::new().build(Vec::new()).expect("Failed to create LZ4 encoder");
    if let Err(_) = encoder.write_all(data) { return None}
    let (compressed, result) = encoder.finish();
    if let Err(_) = result { return None}
    Some(compressed)
}

#[cfg(any(feature = "auto_encode_response",feature = "encode_files"))]

fn b2zip_encode(data:&[u8])->Option<Vec<u8>>{
    let mut encoder = bzip2::write::BzEncoder::new(Vec::new(),bzip2::Compression::best());
    if encoder.write_all(data).is_err() { return None}
    if let Ok(res) = encoder.finish() {
        return  Some(res);
    }
    None
}



// ======================================================================
// NEW: Decoder
// ======================================================================

/// default limit for decoded output (protection against decompression bombs)
pub(crate) const DEFAULT_MAX_DECODED_SIZE: usize = 4 * 1024 * 1024;
/// cap concurrent in-flight decodes so many simultaneous bombs cannot exhaust RAM
const MAX_CONCURRENT_DECODES: usize = 16;

static INFLIGHT_DECODES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(crate) struct DecodeGuard;

impl DecodeGuard {
    pub(crate) fn acquire() -> Option<Self> {
        let mut cur = INFLIGHT_DECODES.load(std::sync::atomic::Ordering::Relaxed);
        loop {
            if cur >= MAX_CONCURRENT_DECODES {
                return None;
            }
            match INFLIGHT_DECODES.compare_exchange_weak(
                cur,
                cur + 1,
                std::sync::atomic::Ordering::Acquire,
                std::sync::atomic::Ordering::Relaxed,
            ) {
                Ok(_) => return Some(Self),
                Err(next) => cur = next,
            }
        }
    }
}

impl Drop for DecodeGuard {
    fn drop(&mut self) {
        INFLIGHT_DECODES.fetch_sub(1, std::sync::atomic::Ordering::Release);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReadLimitErr {
    TooLarge,
    Invalid,
}

/// for decoding data that was encoded with one of the supported algorithms
///
/// it takes the bytes and the `Content-Encoding` header value (if any),
/// checks whether the header contains a known algorithm and decodes the bytes with it
///
/// ```ignore
/// let decoder = Decoder::new(&bytes, Some("gzip"));
/// if let Some(plain) = decoder.decode() {
///     // use plain
/// }
/// ```
pub struct ContentDecoder<'a> {
    data: &'a [u8],
    content_encoding: EncodingLogic,
    max_size: usize,
}

impl<'a> ContentDecoder<'a> {

    /// creating new [Decoder] from the encoded bytes and the `Content-Encoding` header value
    pub fn new(data: &'a [u8], content_encoding: EncodingLogic) -> Self {
        ContentDecoder {
            data,
            content_encoding,
            max_size: DEFAULT_MAX_DECODED_SIZE,
        }
    }

    /// for setting the maximum size of the decoded output
    /// (decoding fails when the output would be larger)
    pub fn set_max_size(mut self, max: usize) -> Self {
        self.max_size = max;
        self
    }

    /// checks the header and returns the known algorithm it contains
    /// returns [None] when there is no header or no known algorithm in it
    pub fn detect(header:&str) -> Option<EncodingLogic> {

        if header.contains("br") {
            Some(EncodingLogic::Brotli)
        } else if header.contains("zstd") {
            Some(EncodingLogic::Zstd)
        } else if header.contains("gzip") {
            Some(EncodingLogic::Gzip)
        } else if header.contains("deflate") {
            Some(EncodingLogic::Deflate)
        } else if header.contains("lz4") {
            Some(EncodingLogic::Lz4)
        } else if header.contains("bzip2") {
            Some(EncodingLogic::Bzip2)
        } else if header.contains("snappy") {
            Some(EncodingLogic::Snappy)
        } else {
            None
        }
    }



    /// decodes the bytes when the caller already holds a [`DecodeGuard`]
    pub(crate) fn decode_guarded(&self) -> Option<Vec<u8>> {
        match self.content_encoding {
            EncodingLogic::Zstd => zstd_decode(self.data, self.max_size),
            EncodingLogic::Brotli => brotli_decode(self.data, self.max_size),
            EncodingLogic::Gzip => gzip_decode(self.data, self.max_size),
            EncodingLogic::Deflate => deflate_decode(self.data, self.max_size),
            EncodingLogic::Lz4 => lz4_decode(self.data, self.max_size),
            EncodingLogic::Bzip2 => b2zip_decode(self.data, self.max_size),
            EncodingLogic::Snappy => snappy_decode(self.data, self.max_size),
            _ => None,
        }
    }

    /// decodes the bytes with the algorithm found in the header
    /// returns [None] when no known algorithm was found, the data is corrupt,
    /// or the output is bigger than the max size
    pub fn decode(&self) -> Option<Vec<u8>> {
        let _guard = DecodeGuard::acquire()?;
        self.decode_guarded()
    }


}

/// reads everything from the reader but fails if more than `max` bytes are produced
fn read_limited<R: Read>(reader: R, max: usize) -> Result<Vec<u8>, ReadLimitErr> {
    let mut out = Vec::new();
    let mut limited = reader.take(max as u64 + 1);
    if limited.read_to_end(&mut out).is_err() { return Err(ReadLimitErr::Invalid) }
    if out.len() > max { return Err(ReadLimitErr::TooLarge) }
    Ok(out)
}

fn gzip_decode(data: &[u8], max: usize) -> Option<Vec<u8>> {
    read_limited(flate2::read::GzDecoder::new(data), max).ok()
}
/// accepts zlib-wrapped deflate (what HTTP specifies) and raw deflate (what [deflate_encode] makes)
fn deflate_decode(data: &[u8], max: usize) -> Option<Vec<u8>> {
    match read_limited(flate2::read::ZlibDecoder::new(data), max) {
        Ok(out) => Some(out),
        // Do not retry raw deflate when zlib already blew past the size cap
        Err(ReadLimitErr::TooLarge) => None,
        Err(ReadLimitErr::Invalid) => read_limited(flate2::read::DeflateDecoder::new(data), max).ok(),
    }
}
fn zstd_decode(data: &[u8], max: usize) -> Option<Vec<u8>> {
    read_limited(zstd::stream::read::Decoder::new(data).ok()?, max).ok()
}
fn brotli_decode(data: &[u8], max: usize) -> Option<Vec<u8>> {
    read_limited(brotli::Decompressor::new(data, 4096), max).ok()
}
fn snappy_decode(data: &[u8], max: usize) -> Option<Vec<u8>> {
    read_limited(snap::read::FrameDecoder::new(data), max).ok()
}
fn lz4_decode(data: &[u8], max: usize) -> Option<Vec<u8>> {
    read_limited(lz4::Decoder::new(data).ok()?, max).ok()
}
fn b2zip_decode(data: &[u8], max: usize) -> Option<Vec<u8>> {
    read_limited(bzip2::read::BzDecoder::new(data), max).ok()
}