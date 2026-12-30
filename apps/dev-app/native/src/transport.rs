//! The phone's WebView, native calls, the inspector and file transfers share a single
//! loopback origin. Each connection to it has its own authenticated TLS 1.3 stream to
//! the paired computer. The server still checks the session cookie or pairing token.
use std::collections::VecDeque;
use std::io;
use std::net::Ipv4Addr;
use std::sync::{Arc, PoisonError, Weak};
use std::time::Duration;

use laranative_dev_protocol::ConnectLink;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio_rustls::{TlsConnector, client::TlsStream, rustls::pki_types::ServerName};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(6);
/// How long the computer gets to open the first connection through an iPhone's cable: it tries
/// twice a second, and looks for phones every couple of seconds.
const CABLE_TIMEOUT: Duration = Duration::from_secs(4);
/// How long a connection the computer opened gets to answer, before the next is tried.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(2);
/// How many connections the computer opened are kept here to be used.
const WAITING: usize = 16;
/// How long until a listening socket that failed is opened again.
const REOPEN_EVERY: Duration = Duration::from_millis(100);
/// Set on a simulator, it waits for the computer as an iPhone does, to try that without one.
const CABLE_ON_SIMULATOR: &str = "LARANATIVE_DEV_CABLE";

/// The task owns both the listening socket and every stream opened for this preview.
pub(super) struct Preview {
    forwarding: JoinHandle<()>,
    listening: Arc<Notify>,
    road: Arc<Road>,
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.forwarding.abort();
    }
}

impl Preview {
    pub(super) async fn start(remote: &ConnectLink) -> Result<(Self, ConnectLink), String> {
        let road = if remote.is_over_usb() && computer_connects() {
            Road::Cable(Cable::on(port(remote)?).await.map_err(|_| "Another app has the USB connection's port.")?)
        } else {
            Road::Address(format!("{}:{}", host(remote)?, port(remote)?))
        };
        Self::over(road, remote).await
    }

    async fn over(road: Road, remote: &ConnectLink) -> Result<(Self, ConnectLink), String> {
        let connector = remote.tls_connector()?;
        // Verify the key before opening the local session. Reuse this stream for the socket.
        let first = road.connect(&connector, road.first_timeout()).await?;
        let mut local = remote.clone();
        local.url = remote.preview_url();
        let port = local.url.port().ok_or("Invalid local preview address")?;
        let listener = Listener::bind(port)
            .await
            .map_err(|_| "The local preview port is busy. Close the other preview and retry.")?;
        let (listening, road) = (Arc::clone(&listener.again), Arc::new(road));
        let forwarding = tokio::spawn(forward(listener, Arc::clone(&road), connector, first));
        Ok((Self { forwarding, listening, road }, local))
    }

    /// Listen afresh on the preview's ports. iOS can take an app's listening sockets while it's in
    /// the background, so this is for when it's back. Open connections aren't touched.
    #[cfg_attr(not(target_os = "ios"), allow(dead_code))]
    pub(super) fn listen_again(&self) {
        self.listening.notify_one();
        if let Road::Cable(cable) = &*self.road {
            cable.listening.notify_one();
        }
    }
}

/// Whether USB is an iPhone's: the computer connects to the phone, not the phone to the computer. A
/// simulator has no cable, and its loopback is the Mac's, where the dev server is.
fn computer_connects() -> bool {
    cfg!(target_os = "ios") && (!cfg!(target_abi = "sim") || std::env::var_os(CABLE_ON_SIMULATOR).is_some())
}

fn host(link: &ConnectLink) -> Result<&str, String> {
    Ok(link.url.host_str().ok_or("Missing preview server address")?)
}

fn port(link: &ConnectLink) -> Result<u16, String> {
    Ok(link.url.port_or_known_default().ok_or("Missing preview port")?)
}

/// A port on this phone's loopback, listened on for as long as this lives.
struct Listener {
    port: u16,
    socket: Option<TcpListener>,
    /// Told to open the socket again.
    again: Arc<Notify>,
}

impl Listener {
    async fn bind(port: u16) -> io::Result<Self> {
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
        Ok(Self { port, socket: Some(socket), again: Arc::default() })
    }

    /// The next connection, or `None` when the socket was opened again: one that failed, or that
    /// iOS may have taken.
    async fn accept(&mut self) -> Option<TcpStream> {
        if let Some(socket) = &self.socket {
            tokio::select! {
                accepted = socket.accept() => {
                    if let Ok((stream, _)) = accepted {
                        let _ = stream.set_nodelay(true);
                        return Some(stream);
                    }
                    tokio::time::sleep(REOPEN_EVERY).await;
                }
                () = self.again.notified() => {}
            }
            // Closed first, so the port's free...
            self.socket = None;
        }
        self.socket = TcpListener::bind((Ipv4Addr::LOCALHOST, self.port)).await.ok();
        if self.socket.is_none() {
            tokio::time::sleep(REOPEN_EVERY).await;
        }
        None
    }
}

/// How the phone reaches the computer.
enum Road {
    /// The computer's address on the network, or the port `adb reverse` gives an Android phone.
    Address(String),
    /// An iPhone's cable.
    Cable(Arc<Cable>),
}

impl Road {
    fn first_timeout(&self) -> Duration {
        match self {
            Self::Address(_) => CONNECT_TIMEOUT,
            Self::Cable(_) => CABLE_TIMEOUT,
        }
    }

    async fn connect(&self, connector: &TlsConnector, timeout: Duration) -> Result<TlsStream<TcpStream>, String> {
        tokio::time::timeout(timeout, async {
            match self {
                Self::Address(address) => {
                    let stream = TcpStream::connect(address).await.map_err(|_| "Could not reach your computer.")?;
                    let _ = stream.set_nodelay(true);
                    secure(connector, stream).await.map_err(|_| unverified())
                }
                Self::Cable(cable) => cable.connect(connector).await,
            }
        })
        .await
        .map_err(|_| "The encrypted connection timed out.")?
    }
}

/// Start TLS with the computer. A fixed SNI keeps the project's address out of TLS metadata. The
/// QR key, not a DNS name, identifies the server, including on the USB path.
async fn secure(connector: &TlsConnector, stream: TcpStream) -> io::Result<TlsStream<TcpStream>> {
    let name = ServerName::try_from("preview.laranative.invalid").expect("valid server name");
    connector.connect(name, stream).await
}

fn unverified() -> String {
    "Could not verify the encrypted connection. Scan the code from laranative dev again.".to_owned()
}

/// The cable between an iPhone and the computer. Apple's USB service only connects the computer to
/// the phone, so `laranative dev` opens connections to the dev server's port here ahead of time,
/// and each one waits until the phone needs it.
///
/// Another app on the phone could connect too, and only waste time: the computer has to prove it
/// holds the scanned key on each, before it's sent anything.
struct Cable {
    port: u16,
    waiting: Arc<Waiting>,
    listening: Arc<Notify>,
    accepting: JoinHandle<()>,
}

/// The connections waiting to be used.
#[derive(Default)]
struct Waiting {
    streams: std::sync::Mutex<VecDeque<TcpStream>>,
    arrived: Notify,
}

impl Waiting {
    fn streams(&self) -> std::sync::MutexGuard<'_, VecDeque<TcpStream>> {
        self.streams.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn add(&self, stream: TcpStream) {
        let mut streams = self.streams();
        if streams.len() == WAITING {
            streams.pop_front();
        }
        streams.push_back(stream);
        self.arrived.notify_one();
    }

    /// The newest: older ones may be from before `laranative dev` started again.
    async fn next(&self) -> TcpStream {
        loop {
            if let Some(stream) = self.streams().pop_back() {
                return stream;
            }
            self.arrived.notified().await;
        }
    }
}

impl Drop for Cable {
    fn drop(&mut self) {
        self.accepting.abort();
    }
}

impl Cable {
    /// The cable, on the dev server's `port`. Two previews on the same port share it: connecting to
    /// another project starts before the last one's is let go.
    async fn on(port: u16) -> io::Result<Arc<Self>> {
        static OPEN: tokio::sync::Mutex<Vec<Weak<Cable>>> = tokio::sync::Mutex::const_new(Vec::new());

        let mut open = OPEN.lock().await;
        open.retain(|cable| cable.strong_count() > 0);
        if let Some(cable) = open.iter().filter_map(Weak::upgrade).find(|cable| cable.port == port) {
            return Ok(cable);
        }
        let cable = Arc::new(Self::open(port).await?);
        open.push(Arc::downgrade(&cable));
        Ok(cable)
    }

    async fn open(port: u16) -> io::Result<Self> {
        let mut listener = Listener::bind(port).await?;
        let (waiting, listening) = (Arc::new(Waiting::default()), Arc::clone(&listener.again));
        let arriving = Arc::clone(&waiting);
        let accepting = tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Some(stream) => arriving.add(stream),
                    // The ones from before may be gone with the socket, and the computer opens more...
                    None => arriving.streams().clear(),
                }
            }
        });
        Ok(Self { port, waiting, listening, accepting })
    }

    async fn connect(&self, connector: &TlsConnector) -> Result<TlsStream<TcpStream>, String> {
        loop {
            let stream = self.waiting.next().await;
            match tokio::time::timeout(HANDSHAKE_TIMEOUT, secure(connector, stream)).await {
                Ok(Ok(stream)) => return Ok(stream),
                // It answered, and isn't the computer whose code was scanned...
                Ok(Err(error)) if error.kind() == io::ErrorKind::InvalidData => return Err(unverified()),
                // ...or the computer closed it as it waited: `laranative dev` started again, or the
                // cable came out.
                Ok(Err(_)) | Err(_) => {}
            }
        }
    }
}

async fn forward(mut listener: Listener, road: Arc<Road>, connector: TlsConnector, first: TlsStream<TcpStream>) {
    let mut connections = tokio::task::JoinSet::new();
    let mut first = Some(first);
    loop {
        tokio::select! {
            Some(_) = connections.join_next() => {}
            local = listener.accept(), if connections.len() < 128 => {
                let Some(mut local) = local else { continue };
                let (connector, road, ready) = (connector.clone(), Arc::clone(&road), first.take());
                connections.spawn(async move {
                    let mut encrypted = match ready {
                        Some(stream) => stream,
                        None => match road.connect(&connector, CONNECT_TIMEOUT).await {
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

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio_rustls::TlsAcceptor;
    use tokio_rustls::rustls::crypto::aws_lc_rs::{default_provider, sign::any_supported_type};
    use tokio_rustls::rustls::server::AlwaysResolvesServerRawPublicKeys;
    use tokio_rustls::rustls::sign::CertifiedKey;
    use tokio_rustls::rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer, version};

    use super::*;

    /// A dev server's identity: its connect link through the cable, and its end of TLS.
    fn computer(seed: u8, port: u16) -> (ConnectLink, TlsAcceptor) {
        // An Ed25519 key in PKCS #8, around its 32 secret bytes...
        let mut pkcs8 = vec![0x30, 0x2e, 2, 1, 0, 0x30, 5, 6, 3, 0x2b, 0x65, 0x70, 4, 0x22, 4, 0x20];
        pkcs8.extend([seed; 32]);
        let key = any_supported_type(&PrivatePkcs8KeyDer::from(pkcs8).into()).unwrap();
        let public = key.public_key().unwrap();
        let link = ConnectLink::new(format!("https://127.0.0.1:{port}").parse().unwrap(), "secret")
            .with_server_key(public.as_ref());
        let key = CertifiedKey::new(vec![public.as_ref().to_vec().into()], key);
        let config = ServerConfig::builder_with_provider(Arc::new(default_provider()))
            .with_protocol_versions(&[&version::TLS13])
            .unwrap()
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(AlwaysResolvesServerRawPublicKeys::new(Arc::new(key))));
        (link, TlsAcceptor::from(Arc::new(config)))
    }

    async fn free_port() -> u16 {
        TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port()
    }

    /// What `laranative dev` does: keep a few connections waiting on the phone, and answer each
    /// that's used, here by saying back what it's told in capitals.
    fn plug_in(port: u16, tls: TlsAcceptor) -> tokio::task::JoinSet<()> {
        let mut spares = tokio::task::JoinSet::new();
        for _ in 0..3 {
            let tls = tls.clone();
            spares.spawn(async move {
                let mut used = tokio::task::JoinSet::new();
                loop {
                    let Ok(stream) = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await else {
                        tokio::time::sleep(Duration::from_millis(20)).await;
                        continue;
                    };
                    let mut first = [0];
                    if !matches!(stream.peek(&mut first).await, Ok(1)) {
                        tokio::time::sleep(Duration::from_millis(20)).await;
                        continue;
                    }
                    let tls = tls.clone();
                    used.spawn(async move {
                        let Ok(mut stream) = tls.accept(stream).await else { return };
                        let mut text = [0; 64];
                        while let Ok(read @ 1..) = stream.read(&mut text).await {
                            let _ = stream.write_all(&text[..read].to_ascii_uppercase()).await;
                            let _ = stream.flush().await;
                        }
                    });
                }
            });
        }
        spares
    }

    /// Ask the app's page, through the preview, as the phone's WebView does.
    async fn says(local: &ConnectLink, text: &str) -> io::Result<String> {
        let mut page = TcpStream::connect(("127.0.0.1", local.url.port().unwrap())).await?;
        page.write_all(text.as_bytes()).await?;
        let mut heard = vec![0; text.len()];
        tokio::time::timeout(Duration::from_secs(8), page.read_exact(&mut heard)).await??;
        Ok(String::from_utf8(heard).unwrap())
    }

    async fn over_the_cable(link: &ConnectLink) -> Result<(Preview, ConnectLink), String> {
        Preview::over(Road::Cable(Cable::on(port(link)?).await.unwrap()), link).await
    }

    #[tokio::test]
    async fn an_iphone_uses_the_connections_the_computer_opens_through_its_cable() {
        let (link, tls) = computer(1, free_port().await);
        let _cable = plug_in(port(&link).unwrap(), tls);
        let (_preview, local) = over_the_cable(&link).await.unwrap();
        assert!(local.is_preview_relay());
        // More at once than wait at any time...
        let asked: Vec<_> = (0..10).map(|index| format!("hello {index}")).collect();
        let heard = futures_util::future::join_all(asked.iter().map(|text| says(&local, text))).await;
        for (asked, heard) in asked.iter().zip(heard) {
            assert_eq!(heard.unwrap(), asked.to_ascii_uppercase());
        }
    }

    #[tokio::test]
    async fn the_dev_server_starting_again_leaves_nothing_in_the_way() {
        let (link, tls) = computer(2, free_port().await);
        let cable = plug_in(port(&link).unwrap(), tls.clone());
        let (_preview, local) = over_the_cable(&link).await.unwrap();
        assert_eq!(says(&local, "before").await.unwrap(), "BEFORE");
        // The connections it had waiting are still here, and go nowhere...
        drop(cable);
        let _cable = plug_in(port(&link).unwrap(), tls);
        assert_eq!(says(&local, "after").await.unwrap(), "AFTER");
    }

    #[tokio::test]
    async fn coming_back_from_the_background_listens_afresh() {
        let (link, tls) = computer(3, free_port().await);
        let _cable = plug_in(port(&link).unwrap(), tls);
        let (preview, local) = over_the_cable(&link).await.unwrap();
        for _ in 0..3 {
            preview.listen_again();
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert_eq!(says(&local, "back").await.unwrap(), "BACK");
        }
    }

    #[tokio::test]
    async fn another_project_on_the_same_port_can_follow_and_another_computer_cannot_pretend() {
        let port = free_port().await;
        let (first, tls) = computer(4, port);
        let cable = plug_in(port, tls);
        let (_first, _) = over_the_cable(&first).await.unwrap();

        // Still the first project at the other end: it can't prove it holds the second's key...
        let (second, tls) = computer(5, port);
        let refused = over_the_cable(&second).await.err().expect("another key");
        assert!(refused.starts_with("Could not verify"), "{refused}");
        // ...then the second takes its place, while the first's preview is still open.
        drop(cable);
        let _cable = plug_in(port, tls);
        let (_second, local) = over_the_cable(&second).await.unwrap();
        assert_eq!(says(&local, "second").await.unwrap(), "SECOND");
    }

    #[tokio::test]
    async fn with_nothing_plugged_in_the_cable_gives_up() {
        let (link, _) = computer(6, free_port().await);
        assert!(over_the_cable(&link).await.is_err());
    }
}
