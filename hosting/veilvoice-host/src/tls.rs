// SPDX-License-Identifier: GPL-3.0-or-later
//! HTTPS for VPS mode.
//!
//! Behind Cloudflare with SSL set to Full (strict), Cloudflare connects to the
//! VPS over HTTPS and checks its certificate. The certificate is a Cloudflare
//! origin certificate, made in the Cloudflare dashboard and saved as two PEM
//! files.
//!
//! Handshakes run on their own tasks with a time limit, so a client that opens
//! a connection and sends nothing cannot hold up anyone else's.

use std::io;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, mpsc};
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::ServerConfig;
use tokio_rustls::rustls::pki_types::pem::PemObject;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio_rustls::server::TlsStream;

/// How long a client has to finish the TLS handshake.
const HANDSHAKE_LIMIT: Duration = Duration::from_secs(5);

/// How many handshakes can be in progress at once.
const HANDSHAKES_AT_ONCE: usize = 512;

/// Build the TLS settings from a certificate chain and private key in PEM.
///
/// Only TLS 1.2 and 1.3 with rustls's safe defaults, and HTTP/1.1, which is
/// all the server speaks. Key exchange prefers X25519MLKEM768, so a client
/// that supports it, Cloudflare included, gets post-quantum protection.
pub fn config(cert: &Path, key: &Path) -> Result<Arc<ServerConfig>, String> {
    let chain: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(cert)
        .map_err(|e| format!("cannot read the certificate {}: {e}", cert.display()))?
        .collect::<Result<_, _>>()
        .map_err(|e| format!("cannot read the certificate {}: {e}", cert.display()))?;
    if chain.is_empty() {
        return Err(format!("{} holds no certificate", cert.display()));
    }
    let key = PrivateKeyDer::from_pem_file(key)
        .map_err(|e| format!("cannot read the private key {}: {e}", key.display()))?;
    let provider = Arc::new(tokio_rustls::rustls::crypto::aws_lc_rs::default_provider());
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("TLS setup failed: {e}"))?
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .map_err(|e| format!("the certificate and key do not work together: {e}"))?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

/// A listener that hands axum connections once their handshake is done.
pub struct TlsListener {
    ready: mpsc::Receiver<(TlsStream<TcpStream>, SocketAddr)>,
    local: SocketAddr,
    acceptor: JoinHandle<()>,
}

impl TlsListener {
    pub fn new(tcp: TcpListener, config: Arc<ServerConfig>) -> io::Result<Self> {
        let local = tcp.local_addr()?;
        let (send, ready) = mpsc::channel(64);
        let tls = TlsAcceptor::from(config);
        let limit = Arc::new(Semaphore::new(HANDSHAKES_AT_ONCE));
        let acceptor = tokio::spawn(async move {
            loop {
                let Ok((stream, peer)) = tcp.accept().await else {
                    // Usually too many open files. Wait rather than spin.
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                };
                // Over the limit, the connection is dropped at once rather
                // than queued, so a flood cannot grow memory without bound.
                let Ok(permit) = limit.clone().try_acquire_owned() else {
                    continue;
                };
                let (tls, send) = (tls.clone(), send.clone());
                tokio::spawn(async move {
                    if let Ok(Ok(stream)) =
                        tokio::time::timeout(HANDSHAKE_LIMIT, tls.accept(stream)).await
                    {
                        drop(permit);
                        let _ = send.send((stream, peer)).await;
                    }
                });
            }
        });
        Ok(Self {
            ready,
            local,
            acceptor,
        })
    }
}

impl Drop for TlsListener {
    /// Stops accepting, which frees the port when the server stops.
    fn drop(&mut self) {
        self.acceptor.abort();
    }
}

impl axum::serve::Listener for TlsListener {
    type Io = TlsStream<TcpStream>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        match self.ready.recv().await {
            Some(pair) => pair,
            // The accept loop has gone, so nothing more will arrive.
            None => std::future::pending().await,
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        Ok(self.local)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_files_are_named_in_the_error() {
        let err = config(
            Path::new("/nonexistent/origin.pem"),
            Path::new("/nonexistent/origin.key"),
        )
        .unwrap_err();
        assert!(err.contains("origin.pem"), "{err}");
    }

    #[test]
    fn a_file_with_no_certificate_is_refused() {
        let path =
            std::env::temp_dir().join(format!("veilvoice-host-empty-{}.pem", std::process::id()));
        std::fs::write(&path, "not a certificate\n").unwrap();
        let err = config(&path, &path).unwrap_err();
        assert!(err.contains("no certificate"), "{err}");
        std::fs::remove_file(path).unwrap();
    }
}
