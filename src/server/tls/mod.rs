#![cfg(feature = "support_tls")]
use std::path::Path;
#[cfg(not(feature = "use_io_uring"))]
use tokio_rustls::rustls::pki_types::{CertificateDer,PrivateKeyDer};
#[cfg(feature = "use_io_uring")]
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls_pemfile::{certs, private_key};
use std::io::{self, BufReader, ErrorKind};
use std::fs::File;
use crate::server::TLSCertificate;


pub fn generate_tls_configurations(config:&TLSCertificate)->Result<rustls::server::ServerConfig,()>{
    let certs = load_certs(Path::new(&config.tls_cert));
    let key = load_key(Path::new(&config.tls_key));
    if let Ok( mut certs ) = certs {
        if let Some(tls_bundle) = &config.tls_ca_bundle {
            let ca_bundle = load_certs(Path::new(tls_bundle));
            if let Ok(mut ca_bundle) = ca_bundle {
                certs.append(&mut ca_bundle);
            }
        }

       if let Ok(key) = key {
           let config = rustls::ServerConfig::builder()
               .with_no_client_auth()
               .with_single_cert(certs, key);

             if let Ok(mut config) = config {
                 #[cfg(not(feature = "use_only_http1"))]
                 config.alpn_protocols.push(b"h2".to_vec());
                 config.alpn_protocols.push(b"http/1.1".to_vec());
                 return Ok(config);
             }
       }
    }
    Err(())
}

fn load_certs(path: &Path) -> io::Result<Vec<CertificateDer<'static>>> {
    certs(&mut BufReader::new(File::open(path)?)).collect()
}

fn load_key(path: &Path) -> io::Result<PrivateKeyDer<'static>> {
    Ok(private_key(&mut BufReader::new(File::open(path)?))
        .unwrap()
        .ok_or(io::Error::new(
            ErrorKind::Other,
            "no private key found".to_string(),
        ))?)
}

#[cfg(feature = "use_io_uring")]
pub struct UringTlsStream {
    stream: tokio_uring::net::TcpStream,
    conn: rustls::ServerConnection,
    tls_read_buf: Vec<u8>,
    tls_write_buf: Vec<u8>,
}

#[cfg(feature = "use_io_uring")]
impl UringTlsStream {
    pub async fn accept(
        stream: tokio_uring::net::TcpStream,
        config: std::sync::Arc<rustls::ServerConfig>,
    ) -> Result<Self, ()> {
        let conn = rustls::ServerConnection::new(config).map_err(|_| ())?;
        let mut tls = Self {
            stream,
            conn,
            tls_read_buf: vec![0u8; 8192],
            tls_write_buf: Vec::with_capacity(8192),
        };
        while tls.conn.is_handshaking() {
            tls.flush_tls_writes().await.map_err(|_| ())?;
            if !tls.conn.is_handshaking() {
                break;
            }
            if tls.conn.wants_read() {
                let buf = std::mem::take(&mut tls.tls_read_buf);
                let (res, returned) = tls.stream.read(buf).await;
                tls.tls_read_buf = returned;
                let n = res.map_err(|_| ())?;
                if n == 0 {
                    return Err(());
                }
                let mut slice = &tls.tls_read_buf[..n];
                while !slice.is_empty() {
                    if tls.conn.read_tls(&mut slice).map_err(|_| ())? == 0 {
                        break;
                    }
                }
                tls.conn.process_new_packets().map_err(|_| ())?;
            }
        }
        tls.flush_tls_writes().await.map_err(|_| ())?;
        Ok(tls)
    }

    async fn flush_tls_writes(&mut self) -> io::Result<()> {
        while self.conn.wants_write() {
            self.tls_write_buf.clear();
            self.conn.write_tls(&mut self.tls_write_buf)?;
            if !self.tls_write_buf.is_empty() {
                let buf = std::mem::take(&mut self.tls_write_buf);
                let (res, returned) = self.stream.write_all(buf).await;
                self.tls_write_buf = returned;
                res?;
            }
        }
        Ok(())
    }

    pub async fn read(&mut self, mut buf: water_buffer::WaterBuffer<u8>) -> (io::Result<usize>, water_buffer::WaterBuffer<u8>) {
        use std::io::Read;
        loop {
            let dst = buf.chunk_mut();
            match self.conn.reader().read(dst) {
                Ok(n) if n > 0 => {
                    buf.advance_mut(n);
                    return (Ok(n), buf);
                }
                Ok(_) => return (Ok(0), buf),
                Err(ref e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(e) => return (Err(e), buf),
            }

            let read_scratch = std::mem::take(&mut self.tls_read_buf);
            let (res, returned) = self.stream.read(read_scratch).await;
            self.tls_read_buf = returned;
            let n = match res {
                Ok(0) => return (Ok(0), buf),
                Ok(n) => n,
                Err(e) => return (Err(e), buf),
            };

            let mut slice = &self.tls_read_buf[..n];
            while !slice.is_empty() {
                match self.conn.read_tls(&mut slice) {
                    Ok(0) => break,
                    Ok(_) => {}
                    Err(e) => return (Err(e), buf),
                }
            }
            if let Err(e) = self.conn.process_new_packets() {
                return (Err(io::Error::new(ErrorKind::InvalidData, e)), buf);
            }
            if let Err(e) = self.flush_tls_writes().await {
                return (Err(e), buf);
            }
        }
    }

    pub async fn write_all(&mut self, buf: water_buffer::WaterBuffer<u8>) -> (io::Result<()>, water_buffer::WaterBuffer<u8>) {
        let res = self.write_all_slice(&buf).await;
        (res, buf)
    }

    pub async fn write_all_slice(&mut self, slice: &[u8]) -> io::Result<()> {
        use std::io::Write;
        self.conn.writer().write_all(slice)?;
        self.flush_tls_writes().await
    }

    pub async fn shutdown(&mut self) {
        self.conn.send_close_notify();
        let _ = self.flush_tls_writes().await;
    }
}