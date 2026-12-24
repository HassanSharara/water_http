#[cfg(feature = "accept_transfer_chunked")]
use bytes::{Buf, Bytes};
#[cfg(feature = "accept_transfer_chunked")]
use crate::http::request::{FieldCallBackResult, MultipartStreamHolder};
#[cfg(feature = "accept_transfer_chunked")]
use crate::server::connection::BodyReadingBuffer;


#[cfg(feature = "accept_transfer_chunked")]
/// check if reading bytes is going well or not
pub type BodyChunksReadingResult = Result<Bytes,()>;

/// incoming body chunked bytes
#[cfg(feature = "accept_transfer_chunked")]
/// for handling multipart from data in both protocols http1 and http2
pub struct BodyChunkedReader<'a> {
    stream_holder:MultipartStreamHolder<'a>,
    reading_buffer:&'a mut BodyReadingBuffer,
    chunk_indexes_count:usize,
    original_left_bytes_length:usize,
    to_advance_bytes: &'a mut Option<usize>,
    total_bytes_received: usize,
}


#[derive(Debug)]
pub struct  Chunk {
    /// refer to the index of chunk between incoming chunks
    pub index:usize,
    /// incoming chunk length
    pub chunk_size:usize
}

#[cfg(feature = "accept_transfer_chunked")]
macro_rules! try_call_back {
    ($callback:expr,$chunk:expr,$data:expr) => {
        match $callback($chunk,$data) {
            Err(_) => {return Err(())}
            Ok(future) => {
                if let Some(future) = future {
                    if future.await.is_err() {return Err(())}
                }
            }
        }
    };
}

#[cfg(feature = "accept_transfer_chunked")]
impl<'a> BodyChunkedReader<'a> {

    /// for creating new [BodyChunkedReader]
    pub (crate) fn new(
        stream_holder:MultipartStreamHolder<'a>,
        reading_buffer:&'a mut BodyReadingBuffer,
        to_advance_bytes:&'a mut Option<usize>
    )->BodyChunkedReader<'a>{
        BodyChunkedReader {
            reading_buffer,
            chunk_indexes_count:0,
            original_left_bytes_length:match &stream_holder {
                MultipartStreamHolder::H1(holder) => { holder.left_bytes.len() }
                MultipartStreamHolder::H2(_) => {0}
            },
            to_advance_bytes,
            stream_holder,
            total_bytes_received: 0,
        }
    }

    /// for polling chunks in order and efficient
    pub async fn on_chunk_detected(&mut self,
                                   mut callback:impl for <'f> FnMut(&'f Chunk,&'f [u8])->FieldCallBackResult<'f>
    )->Result<(),()>{
        let max_allowed = crate::server::get_server_config().max_request_size;
        let chunk_index = &mut self.chunk_indexes_count;
        match &mut self.stream_holder {
            MultipartStreamHolder::H1(holder) => {
                let mut decoder = ChunkDecoder::new(self.total_bytes_received, max_allowed);
                let mut chunk = Chunk { index: *chunk_index, chunk_size: 0 };

                while !decoder.is_done() {
                    // bytes received with the headers come first, then the stream
                    let from_left = !holder.left_bytes.is_empty();
                    if !from_left && self.reading_buffer.is_empty() {
                        self.reading_buffer.default_reserve();
                        match self.reading_buffer.read_buf(holder.stream).await {
                            // closed or failed before the message was complete
                            Ok(0) | Err(_) => return Err(()),
                            Ok(_) => {}
                        }
                    }
                    let input: &[u8] = if from_left {
                        holder.left_bytes
                    } else {
                        self.reading_buffer.chunk()
                    };

                    let (used, event) = decoder.step(input)?;
                    match event {
                        Event::Size(chunk_size) => {
                            chunk = Chunk { index: *chunk_index, chunk_size };
                            *chunk_index += 1;
                        }
                        Event::Data(len) => {
                            try_call_back!(callback, &chunk, &input[used - len..used]);
                        }
                        Event::None => {}
                    }

                    // consume only what the decoder used, the rest is the next request
                    if from_left {
                        holder.left_bytes = &holder.left_bytes[used..];
                        *self.to_advance_bytes =
                            Some(self.original_left_bytes_length - holder.left_bytes.len());
                    } else {
                        self.reading_buffer.advance(used);
                    }
                }
                self.total_bytes_received = decoder.total;
                Ok(())
            }


            MultipartStreamHolder::H2(h2) => {
                let mut chunk_count = *chunk_index;
                let body_reader = h2.batch.body_mut();

                // 1. Process anything currently sitting in our local reading buffer
                let local_chunk = self.reading_buffer.chunk();
                if !local_chunk.is_empty() {
                    let current_chunk = Chunk {
                        index: chunk_count,
                        chunk_size: local_chunk.len(),
                    };
                    try_call_back!(callback, &current_chunk, local_chunk);
                    chunk_count += 1;
                    self.reading_buffer.clear();
                }

                // 2. Drive the active incoming stream
                // Check if the stream has reached EOF natively
                if body_reader.is_end_stream() {
                    *chunk_index = chunk_count;
                    return Ok(());
                }

                // Await the next frame fragment.
                // If this is a half-send, this will unblock the moment frame 1 hits,
                // execute the callback, and exit cleanly so your router handles it immediately.
                if let Some(frame_result) = body_reader.data().await {
                    match frame_result {
                        Ok(raw_bytes) => {
                            let frame_data = raw_bytes.as_ref();
                            if !frame_data.is_empty() {
                                self.total_bytes_received += frame_data.len();
                                if self.total_bytes_received > max_allowed {
                                    return Err(());
                                }
                                let current_chunk = Chunk {
                                    index: chunk_count,
                                    chunk_size: frame_data.len(),
                                };

                                try_call_back!(callback, &current_chunk, frame_data);
                                chunk_count += 1;
                            }
                        }
                        Err(_) => {
                            return Err(());
                        }
                    }
                }

                *chunk_index = chunk_count;
                return Ok(());
            }
        }
    }
}


#[cfg(feature = "accept_transfer_chunked")]
const MAX_SIZE_LINE: usize = 4096;
#[cfg(feature = "accept_transfer_chunked")]
const MAX_TRAILERS: usize = 8192;

#[cfg(feature = "accept_transfer_chunked")]
#[derive(Clone, Copy, PartialEq)]
enum State {
    Size,
    SizeSpace,
    Extension,
    SizeLf,
    Data,
    DataCr,
    DataLf,
    TrailerStart,
    Trailer,
    TrailerLf,
    EndLf,
    Done,
}

#[cfg(feature = "accept_transfer_chunked")]
#[derive(Debug, PartialEq)]
enum Event {
    /// a size line ended, a size of 0 is the last chunk
    Size(usize),
    /// this many bytes of payload, ending at the consumed position
    Data(usize),
    /// input used up, or the message is complete
    None,
}

#[cfg(feature = "accept_transfer_chunked")]
/// Incremental HTTP/1.1 chunked decoder. It can stop and resume at any byte,
/// so framing never has to be buffered.
struct ChunkDecoder {
    state: State,
    /// declared size while reading the size line, then payload bytes still expected
    remaining: usize,
    digits: usize,
    /// length of the current size line, or of the whole trailer section
    line_len: usize,
    total: usize,
    max_total: usize,
}

#[cfg(feature = "accept_transfer_chunked")]
impl ChunkDecoder {
    fn new(total: usize, max_total: usize) -> Self {
        Self { state: State::Size, remaining: 0, digits: 0, line_len: 0, total, max_total }
    }

    /// Consumes input up to the next event and returns how much was consumed.
    /// Bytes after the end of the message are never consumed.
    fn step(&mut self, input: &[u8]) -> Result<(usize, Event), ()> {
        let mut used = 0;
        while used < input.len() && self.state != State::Done {
            if self.state == State::Data {
                let n = self.remaining.min(input.len() - used);
                self.remaining -= n;
                if self.remaining == 0 {
                    self.state = State::DataCr;
                }
                return Ok((used + n, Event::Data(n)));
            }

            let byte = input[used];
            used += 1;

            match self.state {
                State::Size | State::SizeSpace | State::Extension | State::SizeLf => {
                    self.line_len += 1;
                    if self.line_len > MAX_SIZE_LINE {
                        return Err(());
                    }
                }
                State::TrailerStart | State::Trailer | State::TrailerLf | State::EndLf => {
                    self.line_len += 1;
                    if self.line_len > MAX_TRAILERS {
                        return Err(());
                    }
                }
                _ => {}
            }

            self.state = match (self.state, byte) {
                (State::Size, _) if byte.is_ascii_hexdigit() => {
                    let digit = (byte as char).to_digit(16).ok_or(())? as usize;
                    self.remaining = self
                        .remaining
                        .checked_mul(16)
                        .and_then(|v| v.checked_add(digit))
                        .ok_or(())?;
                    self.digits += 1;
                    State::Size
                }
                (State::Size | State::SizeSpace, b' ' | b'\t') if self.digits > 0 => State::SizeSpace,
                (State::Size | State::SizeSpace, b';') if self.digits > 0 => State::Extension,
                (State::Size | State::SizeSpace, b'\r') if self.digits > 0 => State::SizeLf,
                (State::Extension, b'\r') => State::SizeLf,
                (State::Extension, b'\n') => return Err(()),
                (State::Extension, _) => State::Extension,
                (State::SizeLf, b'\n') => {
                    if self.remaining == 0 {
                        self.line_len = 0;
                        State::TrailerStart
                    } else {
                        // reject an oversized chunk before reading it
                        self.total = self.total.checked_add(self.remaining).ok_or(())?;
                        if self.total > self.max_total {
                            return Err(());
                        }
                        State::Data
                    }
                }
                (State::DataCr, b'\r') => State::DataLf,
                (State::DataLf, b'\n') => {
                    self.line_len = 0;
                    State::Size
                }
                (State::TrailerStart, b'\r') => State::EndLf,
                (State::Trailer, b'\r') => State::TrailerLf,
                (State::TrailerStart | State::Trailer, b'\n') => return Err(()),
                (State::TrailerStart | State::Trailer, _) => State::Trailer,
                (State::TrailerLf, b'\n') => State::TrailerStart,
                (State::EndLf, b'\n') => State::Done,
                _ => return Err(()),
            };

            // only a size line ending leads here with digits pending
            if byte == b'\n' && self.digits > 0 && matches!(self.state, State::Data | State::TrailerStart) {
                self.digits = 0;
                return Ok((used, Event::Size(self.remaining)));
            }
        }
        Ok((used, Event::None))
    }

    fn is_done(&self) -> bool {
        self.state == State::Done
    }
}