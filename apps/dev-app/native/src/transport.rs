//! Android's WebView, native calls, the inspector and file transfers share a single
//! loopback origin. Each connection to it has its own authenticated TLS 1.3 stream to
//! the paired computer. The server still checks the session cookie or pairing token.
use std::net::Ipv4Addr;
use std::time::Duration;

use laranative_dev_protocol::ConnectLink;
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::{TlsConnector, client::TlsStream, rustls::pki_types::ServerName};

/// The task owns both the listening socket and every stream opened for this preview.
pub(super) struct Preview(tokio::task::JoinHandle<()>);

impl Drop for Preview {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Preview {
    pub(super) async fn start(remote: &ConnectLink) -> Result<(Self, ConnectLink), String> {
        let connector = remote.tls_connector()?;
        let host = remote.url.host_str().ok_or("Missing preview server address")?;
        let address = format!("{host}:{}", remote.url.port_or_known_default().ok_or("Missing preview port")?);
        // Verify the key before opening the local session. Reuse this stream for the socket.
        let first = connect(&connector, &address).await?;
        let mut local = remote.clone();
        local.url = remote.preview_url();
        let port = local.url.port().ok_or("Invalid local preview address")?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .await
            .map_err(|_| "The local preview port is busy. Close the other preview and retry.")?;
        let task = tokio::spawn(forward(listener, address, connector, first));
        Ok((Self(task), local))
    }
}

async fn connect(connector: &TlsConnector, address: &str) -> Result<TlsStream<TcpStream>, String> {
    tokio::time::timeout(Duration::from_secs(6), async {
        let stream = TcpStream::connect(address).await.map_err(|_| "Could not reach your computer.")?;
        let _ = stream.set_nodelay(true);
        // A fixed SNI keeps the project's address out of TLS metadata. The QR key, not
        // a DNS name, identifies the server, including on the USB path.
        let name = ServerName::try_from("preview.laranative.invalid").expect("valid server name");
        connector.connect(name, stream).await.map_err(|_| {
            "Could not verify the encrypted connection. Scan the code from laranative dev again.".to_owned()
        })
    })
    .await
    .map_err(|_| "The encrypted connection timed out.")?
}

async fn forward(listener: TcpListener, address: String, connector: TlsConnector, first: TlsStream<TcpStream>) {
    let mut connections = tokio::task::JoinSet::new();
    let mut first = Some(first);
    loop {
        tokio::select! {
            Some(_) = connections.join_next() => continue,
            next = listener.accept(), if connections.len() < 128 => {
                let Ok((mut local, _)) = next else {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                };
                let _ = local.set_nodelay(true);
                let (connector, address, ready) = (connector.clone(), address.clone(), first.take());
                connections.spawn(async move {
                    let mut encrypted = match ready {
                        Some(stream) => stream,
                        None => match connect(&connector, &address).await {
                            Ok(stream) => stream,
                            Err(_) => return,
                        }
                    };
                    let _ = tokio::io::copy_bidirectional(&mut local, &mut encrypted).await;
                });
            }
        }
    }
}
