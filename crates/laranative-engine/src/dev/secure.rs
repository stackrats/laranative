//! An identity per project, outside the tree served by Vite. Reuse it on restarts so a
//! saved pairing still works, without reusing credentials sent by older plaintext clients.
use std::io::{self, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::ConnectInfo;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use hyper_util::{rt::TokioIo, service::TowerToHyperService};
use laranative_dev_protocol::ConnectLink;
use tokio::net::TcpListener;
use tokio_rustls::{
    TlsAcceptor,
    rustls::{
        self, ServerConfig, crypto::aws_lc_rs as provider, pki_types::PrivatePkcs8KeyDer,
        server::AlwaysResolvesServerRawPublicKeys, sign::CertifiedKey,
    },
};
use url::Url;

pub(super) fn pair(dir: &Path, url: Url) -> io::Result<(ConnectLink, TlsAcceptor)> {
    let path = dir.join("preview-tls.key");
    // Create both secrets together. A second process opening the same project must use
    // the winning key, not silently replace it while a server is running.
    if !path.try_exists()? {
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        let mut secret = [0u8; 32];
        getrandom::fill(&mut secret).map_err(io::Error::other)?;
        let key = aws_lc_rs::signature::Ed25519KeyPair::generate_pkcs8v1(&aws_lc_rs::rand::SystemRandom::new())
            .map_err(|_| io::Error::other("could not generate the preview TLS key"))?;
        file.write_all(&secret)?;
        file.write_all(key.as_ref())?;
        file.as_file().sync_all()?;
        if let Err(e) = file.persist_noclobber(&path)
            && e.error.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(e.error);
        }
    }
    if !path.symlink_metadata()?.is_file() {
        return Err(io::Error::other("expected a private preview key file"));
    }
    let identity = std::fs::read(&path)?;
    let (secret, pkcs8) = identity.split_at_checked(32).ok_or_else(|| io::Error::other("truncated preview key"))?;
    let signing_key =
        provider::sign::any_supported_type(&PrivatePkcs8KeyDer::from(pkcs8).into()).map_err(io::Error::other)?;
    let spki = signing_key.public_key().ok_or_else(|| io::Error::other("missing preview public key"))?;
    let link = ConnectLink::new(url, URL_SAFE_NO_PAD.encode(secret)).with_server_key(spki.as_ref());
    let key = CertifiedKey::new(vec![spki.as_ref().to_vec().into()], signing_key);
    let config = ServerConfig::builder_with_provider(Arc::new(provider::default_provider()))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(io::Error::other)?
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(AlwaysResolvesServerRawPublicKeys::new(Arc::new(key))));
    Ok((link, TlsAcceptor::from(Arc::new(config))))
}

/// Serve every phone route (including upgrades) inside TLS. The optional public APK
/// download has a separate, GET-only router and never reaches the preview router.
pub(super) async fn serve(
    listener: TcpListener,
    tls: TlsAcceptor,
    router: axum::Router,
    installer: Option<axum::Router>,
) -> io::Result<()> {
    let mut connections = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            Some(_) = connections.join_next() => continue,
            incoming = listener.accept(), if connections.len() < 256 => {
                let (stream, peer) = incoming?;
                let (tls, router, installer) = (tls.clone(), router.clone(), installer.clone());
                connections.spawn(async move {
                    let _ = stream.set_nodelay(true);
                    let mut first = [0];
                    let timeout = Duration::from_secs(8);
                    if let Some(installer) = installer
                        && matches!(tokio::time::timeout(timeout, stream.peek(&mut first)).await, Ok(Ok(1)))
                        && first[0] == b'G'
                    {
                        let _ = hyper::server::conn::http1::Builder::new()
                            .timer(hyper_util::rt::TokioTimer::new()).header_read_timeout(timeout).keep_alive(false)
                            .serve_connection(TokioIo::new(stream), TowerToHyperService::new(installer)).await;
                        return;
                    }
                    let Ok(Ok(stream)) = tokio::time::timeout(timeout, tls.accept(stream)).await else { return };
                    let service = router.layer(axum::Extension(ConnectInfo(peer)));
                    let _ = hyper::server::conn::http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), TowerToHyperService::new(service))
                        .with_upgrades().await;
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::{get, post};
    use rustls::pki_types::ServerName;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

    #[tokio::test]
    async fn encrypted_preview_checks_the_scanned_key_and_keeps_the_installer_separate() {
        tokio::time::timeout(Duration::from_secs(10), async {
            let dir = tempfile::tempdir().unwrap();
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let url = Url::parse(&format!("https://{address}")).unwrap();
            let (link, tls) = pair(dir.path(), url.clone()).unwrap();
            let scanned = ConnectLink::parse(&link.web()).unwrap();
            assert_eq!(scanned, pair(dir.path(), url.clone()).unwrap().0);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let permissions = dir.path().join("preview-tls.key").metadata().unwrap().permissions();
                assert_eq!(permissions.mode() & 0o077, 0);
            }

            let router = axum::Router::new()
                .route("/preview", get(|| async { "private preview" }))
                .route("/files", post(|bytes: axum::body::Bytes| async move { bytes }));
            let installer = axum::Router::new().route("/install", get(|| async { "installer" }));
            let server = tokio::spawn(serve(listener, tls, router, Some(installer)));
            for (path, expected) in [("/preview", "404 Not Found"), ("/install", "installer")] {
                let mut client = TcpStream::connect(address).await.unwrap();
                client
                    .write_all(
                        format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").as_bytes(),
                    )
                    .await
                    .unwrap();
                let mut reply = String::new();
                client.read_to_string(&mut reply).await.unwrap();
                assert!(reply.contains(expected));
                assert!(!reply.contains("private preview"));
            }

            let name = ServerName::try_from("preview.laranative.invalid").unwrap();
            let other = tempfile::tempdir().unwrap();
            let wrong = pair(other.path(), url).unwrap().0;
            assert!(
                wrong
                    .tls_connector()
                    .unwrap()
                    .connect(name.clone(), TcpStream::connect(address).await.unwrap())
                    .await
                    .is_err()
            );
            let mut client = scanned
                .tls_connector()
                .unwrap()
                .connect(name, TcpStream::connect(address).await.unwrap())
                .await
                .unwrap();
            assert_eq!(client.get_ref().1.protocol_version(), Some(rustls::ProtocolVersion::TLSv1_3));
            let data = vec![0xab; 256 * 1024];
            client
                .write_all(
                    format!(
                        "POST /files HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        data.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
            client.write_all(&data).await.unwrap();
            let mut reply = Vec::new();
            client.read_to_end(&mut reply).await.unwrap();
            assert!(reply.starts_with(b"HTTP/1.1 200") && reply.ends_with(&data));
            server.abort();
        })
        .await
        .unwrap();
    }
}
