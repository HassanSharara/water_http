#![cfg(feature = "accept_transfer_chunked")]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::OnceLock;
use std::time::Duration;

use water_http::http::request::{
    HttpGetterTrait, IBody, IBodyChunks, ParsingBodyMechanism, ParsingBodyResults,
};
use water_http::http::{HttpSenderTrait, ResponseData};
use water_http::server::{HttpContext, ServerConfigurations};
use water_http::{InitControllersRoot, WaterController};

InitControllersRoot! {
    name: TEST_ROOT,
    holder_type: TestHolder,
}

#[derive(Debug)]
pub struct TestHolder;

WaterController! {
    holder -> super::TestHolder,
    name -> TestController,
    functions -> {
        GET -> "/ping" -> ping(context) {
            let _ = context.send_str("pong").await;
        }
        POST -> "/full-bytes" -> full_bytes(context) [super::handle_full_bytes]
        POST -> "/bytes-ef" -> bytes_ef(context) [super::handle_bytes_ef]
        POST -> "/chunk-stream" -> chunk_stream(context) [super::handle_chunk_stream]
        POST -> "/getter-body" -> getter_body(context) [super::handle_getter_body]
        POST -> "/echo-content-length" -> echo_cl(context) [super::handle_full_bytes]
    }
}

async fn handle_full_bytes<H: Send, const HS: usize, const QS: usize>(
    ctx: &mut HttpContext<'_, H, HS, QS>,
) {
    let bytes = match ctx.get_body_full_bytes().await {
        Ok(Some(bytes)) => bytes.clone(),
        Ok(None) => Vec::new(),
        Err(_) => {
            let _ = ctx.send_str("err").await;
            return;
        }
    };
    let mut sender = ctx.sender();
    let _ = sender
        .send_data_as_final_response(ResponseData::Slice(&bytes))
        .await;
}

async fn handle_bytes_ef<H: Send, const HS: usize, const QS: usize>(
    ctx: &mut HttpContext<'_, H, HS, QS>,
) {
    let owned = match ctx.get_body_bytes_ef().await {
        Some(Ok(bytes)) => bytes.to_vec(),
        Some(Err(_)) => {
            let _ = ctx.send_str("err").await;
            return;
        }
        None => Vec::new(),
    };
    let mut sender = ctx.sender();
    let _ = sender
        .send_data_as_final_response(ResponseData::Slice(&owned))
        .await;
}

async fn handle_chunk_stream<H: Send, const HS: usize, const QS: usize>(
    ctx: &mut HttpContext<'_, H, HS, QS>,
) {
    let mut collected = Vec::new();
    {
        let mut getter = ctx.getter();
        if let ParsingBodyResults::Chunked(IBodyChunks::Chunked(mut chunk_reader)) = getter
            .get_body_by_mechanism(ParsingBodyMechanism::ChunkedTransferEncoding)
            .await
        {
            if chunk_reader
                .on_chunk_detected(|_chunk, data| {
                    collected.extend_from_slice(data);
                    Ok(None)
                })
                .await
                .is_err()
            {
                let _ = ctx.send_str("err").await;
                return;
            }
        } else {
            let _ = ctx.send_str("not_chunked").await;
            return;
        }
    }
    let mut sender = ctx.sender();
    let _ = sender
        .send_data_as_final_response(ResponseData::Slice(&collected))
        .await;
}

async fn handle_getter_body<H: Send, const HS: usize, const QS: usize>(
    ctx: &mut HttpContext<'_, H, HS, QS>,
) {
    let mut collected = Vec::new();
    {
        let mut getter = ctx.getter();
        match getter.get_body().await {
            ParsingBodyResults::Chunked(IBodyChunks::Chunked(mut chunk_reader)) => {
                if chunk_reader
                    .on_chunk_detected(|_chunk, data| {
                        collected.extend_from_slice(data);
                        Ok(None)
                    })
                    .await
                    .is_err()
                {
                    let _ = ctx.send_str("err").await;
                    return;
                }
            }
            ParsingBodyResults::Chunked(IBodyChunks::Bytes(mut puller)) => {
                if puller
                    .on_chunk(|data| {
                        collected.extend_from_slice(data);
                        Ok(())
                    })
                    .await
                    .is_err()
                {
                    let _ = ctx.send_str("err").await;
                    return;
                }
            }
            ParsingBodyResults::FullBody(IBody::Bytes(b)) => {
                collected.extend_from_slice(b);
            }
            _ => {
                let _ = ctx.send_str("unexpected_body").await;
                return;
            }
        }
    }
    let mut sender = ctx.sender();
    let _ = sender
        .send_data_as_final_response(ResponseData::Slice(&collected))
        .await;
}

static SERVER_PORT: OnceLock<u16> = OnceLock::new();

fn start_test_server() -> u16 {
    *SERVER_PORT.get_or_init(|| {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        std::thread::spawn(move || {
            let config = ServerConfigurations::bind("127.0.0.1", port);
            water_http::RunServer!(config, TEST_ROOT, TestController);
        });

        for _ in 0..100 {
            if TcpStream::connect(("127.0.0.1", port)).is_ok() {
                return port;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("test server failed to start on port {port}");
    })
}

struct PersistentHttpClient {
    reader: BufReader<TcpStream>,
}

impl PersistentHttpClient {
    fn connect(port: u16) -> Self {
        let stream = TcpStream::connect(("127.0.0.1", port)).expect("connect to test server");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("set read timeout");
        stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .expect("set write timeout");
        stream.set_nodelay(true).expect("set nodelay");
        Self {
            reader: BufReader::new(stream),
        }
    }

    fn build_chunked_request(
        path: &str,
        te_value: &str,
        chunks: &[&[u8]],
    ) -> Vec<u8> {
        let mut req = format!(
            "POST {path} HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: {te_value}\r\nContent-Type: application/octet-stream\r\nConnection: keep-alive\r\n\r\n"
        )
        .into_bytes();

        for chunk in chunks {
            if chunk.is_empty() {
                continue;
            }
            req.extend_from_slice(format!("{:x}\r\n", chunk.len()).as_bytes());
            req.extend_from_slice(chunk);
            req.extend_from_slice(b"\r\n");
        }
        req.extend_from_slice(b"0\r\n\r\n");
        req
    }

    fn send_chunked(&mut self, path: &str, te_value: &str, chunks: &[&[u8]]) -> (u16, Vec<u8>) {
        let req = Self::build_chunked_request(path, te_value, chunks);
        self.reader
            .get_mut()
            .write_all(&req)
            .expect("write chunked request");
        self.reader.get_mut().flush().expect("flush");
        self.read_response()
    }

    fn send_chunked_fragmented(
        &mut self,
        path: &str,
        te_value: &str,
        chunks: &[&[u8]],
        fragment_size: usize,
    ) -> (u16, Vec<u8>) {
        let req = Self::build_chunked_request(path, te_value, chunks);
        for part in req.chunks(fragment_size.max(1)) {
            self.reader
                .get_mut()
                .write_all(part)
                .expect("write fragmented chunked request");
            self.reader.get_mut().flush().expect("flush");
            std::thread::yield_now();
        }
        self.read_response()
    }

    fn send_content_length(&mut self, path: &str, body: &[u8]) -> (u16, Vec<u8>) {
        let mut req = format!(
            "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n",
            body.len()
        )
        .into_bytes();
        req.extend_from_slice(body);
        self.reader
            .get_mut()
            .write_all(&req)
            .expect("write content-length request");
        self.reader.get_mut().flush().expect("flush");
        self.read_response()
    }

    fn send_get(&mut self, path: &str) -> (u16, Vec<u8>) {
        let req = format!(
            "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: keep-alive\r\n\r\n"
        );
        self.reader
            .get_mut()
            .write_all(req.as_bytes())
            .expect("write GET request");
        self.reader.get_mut().flush().expect("flush");
        self.read_response()
    }

    fn read_response(&mut self) -> (u16, Vec<u8>) {
        let mut status_line = String::new();
        let n = self
            .reader
            .read_line(&mut status_line)
            .expect("read status line (connection may have closed unexpectedly)");
        assert!(n > 0, "server closed connection prematurely (EOF on status line)");

        let status_code: u16 = status_line
            .split_whitespace()
            .nth(1)
            .expect("status code in status line")
            .parse()
            .expect("parse status code");

        let mut content_length: Option<usize> = None;
        let mut is_chunked = false;
        let mut connection_close = false;

        loop {
            let mut line = String::new();
            let n = self.reader.read_line(&mut line).expect("read header line");
            assert!(n > 0, "unexpected EOF while reading response headers");
            let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
            if trimmed.is_empty() {
                break;
            }
            if let Some((name, value)) = trimmed.split_once(':') {
                let name_lower = name.trim().to_ascii_lowercase();
                let value_trimmed = value.trim();
                if name_lower == "content-length" {
                    content_length = Some(value_trimmed.parse().expect("valid Content-Length"));
                } else if name_lower == "transfer-encoding"
                    && value_trimmed.to_ascii_lowercase().contains("chunked")
                {
                    is_chunked = true;
                } else if name_lower == "connection"
                    && value_trimmed.eq_ignore_ascii_case("close")
                {
                    connection_close = true;
                }
            }
        }

        assert!(
            !connection_close,
            "server responded with Connection: close on keep-alive connection"
        );

        let body = if is_chunked {
            let mut body = Vec::new();
            loop {
                let mut size_line = String::new();
                self.reader
                    .read_line(&mut size_line)
                    .expect("read response chunk size");
                let size_hex = size_line.trim().split(';').next().unwrap_or("");
                let size = usize::from_str_radix(size_hex, 16).expect("valid hex chunk size");
                if size == 0 {
                    let mut end_line = String::new();
                    self.reader
                        .read_line(&mut end_line)
                        .expect("read final chunk CRLF");
                    break;
                }
                let mut chunk = vec![0u8; size];
                self.reader
                    .read_exact(&mut chunk)
                    .expect("read response chunk data");
                body.extend_from_slice(&chunk);
                let mut crlf = [0u8; 2];
                self.reader
                    .read_exact(&mut crlf)
                    .expect("read chunk trailing CRLF");
            }
            body
        } else if let Some(len) = content_length {
            let mut body = vec![0u8; len];
            self.reader
                .read_exact(&mut body)
                .expect("read exact response body");
            body
        } else {
            Vec::new()
        };

        (status_code, body)
    }
}

#[test]
fn aggressive_keep_alive_25_full_bytes_chunked_requests() {
    let port = start_test_server();
    let mut client = PersistentHttpClient::connect(port);

    let te_variants = ["chunked", "CHUNKED", "Chunked"];
    for i in 0..25 {
        let te = te_variants[i % te_variants.len()];
        let (chunks_owned, expected): (Vec<Vec<u8>>, Vec<u8>) = match i % 5 {
            0 => (vec![], vec![]), // empty chunked body: 0\r\n\r\n
            1 => {
                let p = format!("single-chunk-{i}").into_bytes();
                (vec![p.clone()], p)
            }
            2 => {
                let c1 = format!("part1-{i}-").into_bytes();
                let c2 = format!("part2-{i}-").into_bytes();
                let c3 = format!("part3-{i}").into_bytes();
                let exp = [c1.as_slice(), c2.as_slice(), c3.as_slice()].concat();
                (vec![c1, c2, c3], exp)
            }
            3 => {
                // 10 small chunks
                let mut cs = Vec::new();
                let mut exp = Vec::new();
                for k in 0..10 {
                    let c = format!("[{i}:{k}]").into_bytes();
                    exp.extend_from_slice(&c);
                    cs.push(c);
                }
                (cs, exp)
            }
            _ => {
                // 16 KB across 4 chunks
                let c = vec![b'A' + (i as u8 % 26); 4096];
                let exp = [c.as_slice(); 4].concat();
                (vec![c.clone(), c.clone(), c.clone(), c], exp)
            }
        };

        let chunk_refs: Vec<&[u8]> = chunks_owned.iter().map(|v| v.as_slice()).collect();
        let (status, body) = client.send_chunked("/full-bytes", te, &chunk_refs);
        assert_eq!(status, 200, "request {i} failed status");
        assert_eq!(body, expected, "request {i} body mismatch");
    }
}

#[test]
fn aggressive_keep_alive_20_bytes_ef_chunked_requests() {
    let port = start_test_server();
    let mut client = PersistentHttpClient::connect(port);

    for i in 0..20 {
        let c1 = format!("ef-a-{i}-").into_bytes();
        let c2 = vec![b'X'; (i + 1) * 137];
        let c3 = format!("-ef-end-{i}").into_bytes();
        let expected = [c1.as_slice(), c2.as_slice(), c3.as_slice()].concat();

        let (status, body) =
            client.send_chunked("/bytes-ef", "chunked", &[&c1, &c2, &c3]);
        assert_eq!(status, 200, "bytes-ef request {i} failed status");
        assert_eq!(body, expected, "bytes-ef request {i} body mismatch");
    }
}

#[test]
fn aggressive_keep_alive_20_chunk_stream_requests() {
    let port = start_test_server();
    let mut client = PersistentHttpClient::connect(port);

    for i in 0..20 {
        let c1 = format!("stream-{i}-alpha-").into_bytes();
        let c2 = format!("beta-{}", i * 17).into_bytes();
        let c3 = vec![b'Z'; (i % 7 + 1) * 512];
        let expected = [c1.as_slice(), c2.as_slice(), c3.as_slice()].concat();

        let (status, body) =
            client.send_chunked("/chunk-stream", "chunked", &[&c1, &c2, &c3]);
        assert_eq!(status, 200, "chunk-stream request {i} failed status");
        assert_eq!(body, expected, "chunk-stream request {i} body mismatch");
    }
}

#[test]
fn aggressive_keep_alive_20_getter_body_requests() {
    let port = start_test_server();
    let mut client = PersistentHttpClient::connect(port);

    for i in 0..20 {
        let c1 = format!("getter-{i}-").into_bytes();
        let c2 = vec![b'M'; (i + 1) * 64];
        let expected = [c1.as_slice(), c2.as_slice()].concat();

        let (status, body) =
            client.send_chunked("/getter-body", "Chunked", &[&c1, &c2]);
        assert_eq!(status, 200, "getter-body request {i} failed status");
        assert_eq!(body, expected, "getter-body request {i} body mismatch");
    }
}

#[test]
fn aggressive_keep_alive_fragmented_tcp_writes_15_chunked_requests() {
    let port = start_test_server();
    let mut client = PersistentHttpClient::connect(port);

    for i in 0..15 {
        let c1 = format!("frag-{i}-one-").into_bytes();
        let c2 = format!("frag-{i}-two-").into_bytes();
        let c3 = format!("frag-{i}-three").into_bytes();
        let expected = [c1.as_slice(), c2.as_slice(), c3.as_slice()].concat();

        let frag_size = (i % 5) + 1; // 1 to 5 bytes per TCP write!
        let (status, body) = client.send_chunked_fragmented(
            "/full-bytes",
            "chunked",
            &[&c1, &c2, &c3],
            frag_size,
        );
        assert_eq!(status, 200, "fragmented request {i} failed status");
        assert_eq!(body, expected, "fragmented request {i} body mismatch");
    }
}

#[test]
fn aggressive_keep_alive_mixed_chunked_content_length_and_get_30_requests() {
    let port = start_test_server();
    let mut client = PersistentHttpClient::connect(port);

    for i in 0..30 {
        match i % 6 {
            0 => {
                let p = format!("mix-full-{i}").into_bytes();
                let (status, body) = client.send_chunked("/full-bytes", "chunked", &[&p]);
                assert_eq!(status, 200);
                assert_eq!(body, p);
            }
            1 => {
                let p1 = format!("mix-ef-a-{i}-").into_bytes();
                let p2 = format!("mix-ef-b-{i}").into_bytes();
                let exp = [p1.as_slice(), p2.as_slice()].concat();
                let (status, body) = client.send_chunked("/bytes-ef", "CHUNKED", &[&p1, &p2]);
                assert_eq!(status, 200);
                assert_eq!(body, exp);
            }
            2 => {
                let p = format!("mix-stream-{i}").into_bytes();
                let (status, body) = client.send_chunked("/chunk-stream", "chunked", &[&p]);
                assert_eq!(status, 200);
                assert_eq!(body, p);
            }
            3 => {
                let p = format!("mix-getter-{i}").into_bytes();
                let (status, body) = client.send_chunked("/getter-body", "chunked", &[&p]);
                assert_eq!(status, 200);
                assert_eq!(body, p);
            }
            4 => {
                let p = format!("mix-cl-{i}").into_bytes();
                let (status, body) = client.send_content_length("/echo-content-length", &p);
                assert_eq!(status, 200);
                assert_eq!(body, p);
            }
            _ => {
                let (status, body) = client.send_get("/ping");
                assert_eq!(status, 200);
                assert_eq!(body, b"pong");
            }
        }
    }
}

#[test]
fn aggressive_keep_alive_concurrent_connections_each_15_chunked_requests() {
    let port = start_test_server();

    let handles: Vec<_> = (0..8)
        .map(|worker_id| {
            std::thread::spawn(move || {
                let mut client = PersistentHttpClient::connect(port);
                for req_id in 0..15 {
                    let c1 = format!("w{worker_id}-r{req_id}-a-").into_bytes();
                    let c2 = vec![b'0' + (worker_id as u8); (req_id + 1) * 100];
                    let expected = [c1.as_slice(), c2.as_slice()].concat();

                    let path = match req_id % 3 {
                        0 => "/full-bytes",
                        1 => "/bytes-ef",
                        _ => "/chunk-stream",
                    };
                    let (status, body) = client.send_chunked(path, "chunked", &[&c1, &c2]);
                    assert_eq!(
                        status, 200,
                        "worker {worker_id} req {req_id} failed status"
                    );
                    assert_eq!(
                        body, expected,
                        "worker {worker_id} req {req_id} body mismatch"
                    );
                }
            })
        })
        .collect();

    for h in handles {
        h.join().expect("worker thread panicked");
    }
}
