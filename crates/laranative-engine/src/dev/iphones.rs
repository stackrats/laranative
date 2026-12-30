//! The iPhones and iPads plugged into this computer, which reach the dev server through the cable.
//!
//! `adb reverse` gives an Android phone a port that leads here. Apple's USB service, `usbmuxd`,
//! only goes the other way: it connects this computer to a port on the phone. So LaraNative Dev
//! waits on the dev server's port, on the phone's own loopback, and this opens a few connections to
//! it ahead of time. The phone starts TLS on one as it needs it, as it would on a connection of its
//! own, and another takes its place.
//!
//! macOS has `usbmuxd`. Linux has it as a package, and Windows with Apple's own device software.
//! Without it, or with nothing plugged in, there's nothing here to list.

use std::collections::HashMap;
use std::io;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use plist::{Dictionary, Value};
use serde::Serialize;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task::{JoinHandle, JoinSet};

/// Where `usbmuxd` is, for a computer that has it elsewhere: `UNIX:/path` or `host:port`, as
/// Apple's and libimobiledevice's tools read it.
const ADDRESS: &str = "USBMUXD_SOCKET_ADDRESS";
/// How many connections wait on the phone for it to use. A page asks for several files at once.
const SPARE: usize = 6;
/// How long until a phone that isn't waiting for connections is tried again.
const TRY_EVERY: Duration = Duration::from_millis(500);
/// How long `usbmuxd`, or the phone through it, may take to answer.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(3);
/// The longest answer to take from either: they're a few kilobytes.
const LONGEST_ANSWER: usize = 1 << 20;
/// The phone's own service, which says its name and version.
const LOCKDOWN_PORT: u16 = 62078;

/// A phone as the console lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct IphoneView {
    udid: String,
    /// What its owner calls it, or `iPhone` until it says.
    name: String,
    /// Such as `26.5`.
    ios: Option<String>,
    /// Whether LaraNative Dev is on the other end of the cable, waiting or connected.
    connected: bool,
}

pub(crate) struct Iphones {
    usbmuxd: Usbmuxd,
    /// The dev server's port on phones, and the port on this computer it leads to.
    on_phone: u16,
    here: u16,
    plugged: Mutex<HashMap<u64, Plugged>>,
}

/// A phone that's plugged in, and the task that keeps connections waiting on it.
struct Plugged {
    udid: String,
    about: Option<About>,
    /// How many connections the phone holds.
    held: Arc<AtomicUsize>,
    carrying: JoinHandle<()>,
}

impl Drop for Plugged {
    fn drop(&mut self) {
        self.carrying.abort();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct About {
    name: String,
    ios: Option<String>,
}

impl Iphones {
    pub(crate) fn new(on_phone: u16, here: u16) -> Self {
        Self::through(Usbmuxd::find(), on_phone, here)
    }

    fn through(usbmuxd: Usbmuxd, on_phone: u16, here: u16) -> Self {
        Self { usbmuxd, on_phone, here, plugged: Mutex::default() }
    }

    fn plugged(&self) -> MutexGuard<'_, HashMap<u64, Plugged>> {
        self.plugged.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Look again at which phones are plugged in: new ones get their connections, and ones that
    /// have gone lose theirs.
    pub(crate) async fn poll(&self) {
        let listed = answer(self.usbmuxd.phones()).await.unwrap_or_default();
        let unnamed: Vec<u64> = {
            let mut plugged = self.plugged();
            plugged.retain(|id, phone| listed.iter().any(|listed| listed.id == *id && listed.udid == phone.udid));
            for phone in listed {
                plugged.entry(phone.id).or_insert_with(|| {
                    let held = Arc::new(AtomicUsize::new(0));
                    let carrying = tokio::spawn(carry(
                        self.usbmuxd.clone(),
                        phone.id,
                        self.on_phone,
                        self.here,
                        Arc::clone(&held),
                    ));
                    Plugged { udid: phone.udid, about: None, held, carrying }
                });
            }
            plugged.iter().filter(|(_, phone)| phone.about.is_none()).map(|(id, _)| *id).collect()
        };
        for id in unnamed {
            if let Ok(about) = answer(self.usbmuxd.about(id)).await
                && let Some(phone) = self.plugged().get_mut(&id)
            {
                phone.about = Some(about);
            }
        }
    }

    /// The phones plugged in, by name, as the console lists them.
    pub(crate) fn list(&self) -> Vec<IphoneView> {
        let mut phones: Vec<IphoneView> = self
            .plugged()
            .values()
            .map(|phone| IphoneView {
                udid: phone.udid.clone(),
                name: phone.about.as_ref().map_or_else(|| "iPhone".to_owned(), |about| about.name.clone()),
                ios: phone.about.as_ref().and_then(|about| about.ios.clone()),
                connected: phone.held.load(Ordering::Relaxed) > 0,
            })
            .collect();
        phones.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.udid.cmp(&b.udid)));
        phones
    }
}

/// `asked`, unless it takes too long: a phone that's being unplugged can leave it hanging.
async fn answer<T>(asked: impl Future<Output = io::Result<T>>) -> io::Result<T> {
    tokio::time::timeout(ANSWER_TIMEOUT, asked).await.map_err(io::Error::other)?
}

/// Keep [`SPARE`] connections waiting on the phone, for as long as it's plugged in. While
/// LaraNative Dev isn't waiting for them, the phone refuses, and it's tried again.
async fn carry(usbmuxd: Usbmuxd, phone: u64, on_phone: u16, here: u16, held: Arc<AtomicUsize>) {
    let spare = Arc::new(Semaphore::new(SPARE));
    // Dropped with this task, which ends every connection...
    let mut connections = JoinSet::new();
    loop {
        while connections.try_join_next().is_some() {}
        let Ok(slot) = Arc::clone(&spare).acquire_owned().await else { return };
        if let Ok(connection) = answer(usbmuxd.connect(phone, on_phone)).await {
            connections.spawn(lead(connection, here, slot, Held::new(&held)));
        } else {
            drop(slot);
            tokio::time::sleep(TRY_EVERY).await;
        }
    }
}

/// Counts a connection for as long as the phone holds it.
struct Held(Arc<AtomicUsize>);

impl Held {
    fn new(count: &Arc<AtomicUsize>) -> Self {
        count.fetch_add(1, Ordering::Relaxed);
        Self(Arc::clone(count))
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Wait for the phone to use `connection`, then lead it to the dev server, at `here`.
async fn lead(mut connection: Connection, here: u16, slot: OwnedSemaphorePermit, held: Held) {
    // The phone speaks first: it starts TLS. Until then the connection's a spare one.
    let mut first = vec![0; 16 * 1024];
    let read = match connection.read(&mut first).await {
        Ok(read) if read > 0 => read,
        // The phone let it go. Its place stays taken for a moment, so one that accepts and hangs
        // up isn't tried over and over...
        _ => {
            drop(held);
            tokio::time::sleep(TRY_EVERY).await;
            return;
        }
    };
    drop(slot);
    let Ok(mut server) = TcpStream::connect((Ipv4Addr::LOCALHOST, here)).await else { return };
    let _ = server.set_nodelay(true);
    if server.write_all(&first[..read]).await.is_ok() {
        drop(first);
        let _ = tokio::io::copy_bidirectional(&mut connection, &mut server).await;
    }
}

trait Wire: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Wire for T {}
type Connection = Box<dyn Wire>;

/// Apple's USB service, where it listens on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Usbmuxd {
    #[cfg(unix)]
    Unix(std::path::PathBuf),
    Tcp(String),
}

/// A phone as `usbmuxd` lists it. The ID is new each time it's plugged in.
#[derive(Debug, PartialEq, Eq)]
struct Listed {
    id: u64,
    udid: String,
}

impl Usbmuxd {
    fn find() -> Self {
        std::env::var(ADDRESS).ok().and_then(|address| Self::parse(&address)).unwrap_or_else(Self::usual)
    }

    fn usual() -> Self {
        #[cfg(unix)]
        return Self::Unix("/var/run/usbmuxd".into());
        #[cfg(not(unix))]
        Self::Tcp("127.0.0.1:27015".to_owned())
    }

    fn parse(address: &str) -> Option<Self> {
        let address = address.trim();
        match address.strip_prefix("UNIX:") {
            #[cfg(unix)]
            Some(path) if !path.is_empty() => Some(Self::Unix(path.into())),
            // No path, or Windows, where Apple's service has a port.
            Some(_) => None,
            None => address.contains(':').then(|| Self::Tcp(address.to_owned())),
        }
    }

    async fn open(&self) -> io::Result<Connection> {
        Ok(match self {
            #[cfg(unix)]
            Self::Unix(path) => Box::new(tokio::net::UnixStream::connect(path).await?),
            Self::Tcp(address) => {
                let stream = TcpStream::connect(address).await?;
                let _ = stream.set_nodelay(true);
                Box::new(stream)
            }
        })
    }

    /// The phones plugged in by USB. (It lists those that sync over Wi-Fi too: they have the Wi-Fi.)
    async fn phones(&self) -> io::Result<Vec<Listed>> {
        let answer = ask(&mut self.open().await?, request("ListDevices")).await?;
        let listed = answer.get("DeviceList").and_then(Value::as_array).ok_or(io::ErrorKind::InvalidData)?;
        Ok(listed
            .iter()
            .filter_map(|device| {
                let device = device.as_dictionary()?.get("Properties")?.as_dictionary()?;
                (device.get("ConnectionType")?.as_string()? == "USB").then_some(())?;
                Some(Listed {
                    id: device.get("DeviceID")?.as_unsigned_integer()?,
                    udid: device.get("SerialNumber")?.as_string()?.to_owned(),
                })
            })
            .collect())
    }

    /// Connect to `port` on the phone's own loopback.
    async fn connect(&self, phone: u64, port: u16) -> io::Result<Connection> {
        let mut request = request("Connect");
        request.insert("DeviceID".to_owned(), phone.into());
        // In network byte order, whichever this computer's is...
        request.insert("PortNumber".to_owned(), u64::from(port.to_be()).into());
        let mut connection = self.open().await?;
        let answer = ask(&mut connection, request).await?;
        match answer.get("Number").and_then(Value::as_unsigned_integer) {
            // From here on, it's the phone at the other end...
            Some(0) => Ok(connection),
            _ => Err(io::ErrorKind::ConnectionRefused.into()),
        }
    }

    /// The phone's name and version, which it tells any computer it's plugged into.
    async fn about(&self, phone: u64) -> io::Result<About> {
        let mut request = Dictionary::new();
        request.insert("Label".to_owned(), "laranative".into());
        request.insert("Request".to_owned(), "GetValue".into());
        let request = xml(request)?;

        let mut lockdown = self.connect(phone, LOCKDOWN_PORT).await?;
        lockdown.write_u32(u32::try_from(request.len()).map_err(io::Error::other)?).await?;
        lockdown.write_all(&request).await?;
        let length = lockdown.read_u32().await?;
        let answer = read_plist(&mut lockdown, length as usize).await?;
        let value = answer.get("Value").and_then(Value::as_dictionary).ok_or(io::ErrorKind::InvalidData)?;
        let text = |key: &str| value.get(key).and_then(Value::as_string).map(str::to_owned);
        Ok(About { name: text("DeviceName").ok_or(io::ErrorKind::InvalidData)?, ios: text("ProductVersion") })
    }
}

fn request(message: &str) -> Dictionary {
    let mut request = Dictionary::new();
    request.insert("MessageType".to_owned(), message.into());
    request.insert("ProgName".to_owned(), "laranative".into());
    request.insert("ClientVersionString".to_owned(), concat!("laranative ", env!("CARGO_PKG_VERSION")).into());
    request.insert("kLibUSBMuxVersion".to_owned(), 3_u64.into());
    request
}

fn xml(request: Dictionary) -> io::Result<Vec<u8>> {
    let mut xml = Vec::new();
    Value::Dictionary(request).to_writer_xml(&mut xml).map_err(io::Error::other)?;
    Ok(xml)
}

/// Send `usbmuxd` a request and read its answer. Each is a property list after a header of four
/// little-endian numbers: the length with the header, the version, the kind and a tag.
async fn ask(connection: &mut Connection, request: Dictionary) -> io::Result<Dictionary> {
    const HEADER: usize = 16;
    const VERSION: u32 = 1;
    const PLIST: u32 = 8;

    let body = xml(request)?;
    let length = u32::try_from(HEADER + body.len()).map_err(io::Error::other)?;
    let mut message = Vec::with_capacity(HEADER + body.len());
    for number in [length, VERSION, PLIST, 1] {
        message.extend_from_slice(&number.to_le_bytes());
    }
    message.extend_from_slice(&body);
    connection.write_all(&message).await?;

    let length = connection.read_u32_le().await? as usize;
    let mut rest = [0; HEADER - 4];
    connection.read_exact(&mut rest).await?;
    read_plist(connection, length.checked_sub(HEADER).ok_or(io::ErrorKind::InvalidData)?).await
}

async fn read_plist(connection: &mut Connection, length: usize) -> io::Result<Dictionary> {
    if length > LONGEST_ANSWER {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut body = vec![0; length];
    connection.read_exact(&mut body).await?;
    Value::from_reader(io::Cursor::new(body))
        .map_err(io::Error::other)?
        .into_dictionary()
        .ok_or_else(|| io::ErrorKind::InvalidData.into())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use tokio::net::TcpListener;

    use super::*;

    /// A stand-in for `usbmuxd` with one iPhone, whose loopback is this computer's: ports on it
    /// are ports here. Unplugged while `plugged` is false.
    async fn fake_usbmuxd(plugged: Arc<AtomicBool>) -> (Usbmuxd, JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let serving = tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                tokio::spawn(answer_one(stream, plugged.load(Ordering::Relaxed)));
            }
        });
        (Usbmuxd::parse(&address).unwrap(), serving)
    }

    async fn answer_one(mut client: TcpStream, plugged: bool) -> io::Result<()> {
        let length = client.read_u32_le().await? as usize;
        let mut header = [0; 12];
        client.read_exact(&mut header).await?;
        assert_eq!(header[..8], [1, 0, 0, 0, 8, 0, 0, 0], "version 1, a property list");
        let mut body = vec![0; length - 16];
        client.read_exact(&mut body).await?;
        let request = Value::from_reader(io::Cursor::new(body)).unwrap().into_dictionary().unwrap();

        let mut phone = None;
        let answer = match request["MessageType"].as_string().unwrap() {
            "ListDevices" if plugged => {
                let device = |id: u64, over: &str| {
                    let mut about = Dictionary::new();
                    about.insert("ConnectionType".to_owned(), over.into());
                    about.insert("DeviceID".to_owned(), id.into());
                    about.insert("SerialNumber".to_owned(), "00008150-000A1B2C3D4E5F6A".into());
                    let mut device = Dictionary::new();
                    device.insert("DeviceID".to_owned(), id.into());
                    device.insert("Properties".to_owned(), about.into());
                    Value::from(device)
                };
                // The same phone, over USB and as it syncs over Wi-Fi...
                ("DeviceList", Value::Array(vec![device(7, "USB"), device(8, "Network")]))
            }
            "ListDevices" => ("DeviceList", Value::Array(Vec::new())),
            "Connect" => {
                assert_eq!(request["DeviceID"].as_unsigned_integer(), Some(7));
                let port = u16::try_from(request["PortNumber"].as_unsigned_integer().unwrap()).unwrap();
                let port = u16::from_be(port);
                if port == LOCKDOWN_PORT {
                    reply(&mut client, "Number", 0_u64.into()).await?;
                    return lockdown(client).await;
                }
                phone = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.ok();
                ("Number", Value::from(if phone.is_some() { 0_u64 } else { 3 }))
            }
            other => panic!("{other}"),
        };
        reply(&mut client, answer.0, answer.1).await?;
        if let Some(mut phone) = phone {
            tokio::io::copy_bidirectional(&mut client, &mut phone).await?;
        }
        Ok(())
    }

    async fn reply(client: &mut TcpStream, key: &str, value: Value) -> io::Result<()> {
        let mut answer = Dictionary::new();
        answer.insert(key.to_owned(), value);
        let body = xml(answer)?;
        for number in [u32::try_from(16 + body.len()).unwrap(), 1, 8, 1] {
            client.write_u32_le(number).await?;
        }
        client.write_all(&body).await
    }

    async fn lockdown(mut client: TcpStream) -> io::Result<()> {
        let mut request = vec![0; client.read_u32().await? as usize];
        client.read_exact(&mut request).await?;
        assert!(String::from_utf8_lossy(&request).contains("GetValue"));
        let mut value = Dictionary::new();
        value.insert("DeviceName".to_owned(), "Taylor's iPhone".into());
        value.insert("ProductVersion".to_owned(), "26.5".into());
        let mut answer = Dictionary::new();
        answer.insert("Value".to_owned(), value.into());
        let answer = xml(answer)?;
        client.write_u32(u32::try_from(answer.len()).unwrap()).await?;
        client.write_all(&answer).await
    }

    /// Wait for `true`, for a few seconds.
    async fn until(what: &str, mut is: impl FnMut() -> bool) {
        for _ in 0..200 {
            if is() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("{what} never happened");
    }

    /// A free port, for the phone to wait on later.
    async fn free_port() -> u16 {
        TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port()
    }

    #[tokio::test]
    async fn an_iphone_plugged_in_reaches_the_dev_server_through_connections_opened_for_it() {
        let plugged = Arc::new(AtomicBool::new(true));
        let (usbmuxd, _serving) = fake_usbmuxd(Arc::clone(&plugged)).await;
        // The dev server, which says back what it's told, in capitals...
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let here = server.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let (mut stream, _) = server.accept().await.unwrap();
                tokio::spawn(async move {
                    let mut text = [0; 64];
                    while let Ok(read @ 1..) = stream.read(&mut text).await {
                        let _ = stream.write_all(&text[..read].to_ascii_uppercase()).await;
                    }
                });
            }
        });

        let on_phone = free_port().await;
        let iphones = Iphones::through(usbmuxd, on_phone, here);
        iphones.poll().await;
        // Listed once, by the name its owner gave it, though LaraNative Dev isn't open on it...
        let mut expected = IphoneView {
            udid: "00008150-000A1B2C3D4E5F6A".to_owned(),
            name: "Taylor's iPhone".to_owned(),
            ios: Some("26.5".to_owned()),
            connected: false,
        };
        assert_eq!(iphones.list(), [expected.clone()]);

        // ...then it is, and connections are waiting before it needs them...
        let phone = TcpListener::bind((Ipv4Addr::LOCALHOST, on_phone)).await.unwrap();
        let mut waiting = Vec::new();
        for _ in 0..SPARE {
            waiting.push(phone.accept().await.unwrap().0);
        }
        expected.connected = true;
        assert_eq!(iphones.list(), [expected.clone()]);
        assert!(
            tokio::time::timeout(Duration::from_millis(200), phone.accept()).await.is_err(),
            "no more than it keeps spare"
        );
        // ...each leading to the dev server once it's used, with another in its place...
        for (index, stream) in waiting.iter_mut().enumerate() {
            let said = format!("hello {index}");
            stream.write_all(said.as_bytes()).await.unwrap();
            let mut heard = vec![0; said.len()];
            stream.read_exact(&mut heard).await.unwrap();
            assert_eq!(String::from_utf8(heard).unwrap(), said.to_ascii_uppercase());
            tokio::time::timeout(Duration::from_secs(5), phone.accept()).await.expect("another").unwrap();
        }

        // Unplugged, everything open to it closes...
        plugged.store(false, Ordering::Relaxed);
        iphones.poll().await;
        assert!(iphones.list().is_empty());
        let closed = tokio::time::timeout(Duration::from_secs(5), waiting[0].read(&mut [0; 8])).await.unwrap();
        assert!(matches!(closed, Ok(0) | Err(_)), "{closed:?}");
    }

    #[tokio::test]
    async fn a_phone_whose_app_closes_and_opens_gets_its_connections_again() {
        let (usbmuxd, _serving) = fake_usbmuxd(Arc::new(AtomicBool::new(true))).await;
        let on_phone = free_port().await;
        let iphones = Iphones::through(usbmuxd, on_phone, 9);
        iphones.poll().await;
        for _ in 0..2 {
            let phone = TcpListener::bind((Ipv4Addr::LOCALHOST, on_phone)).await.unwrap();
            let waiting = tokio::time::timeout(Duration::from_secs(5), phone.accept()).await.expect("one").unwrap();
            until("the phone being connected", || iphones.list()[0].connected).await;
            drop((waiting, phone));
            until("the phone being let go", || !iphones.list()[0].connected).await;
        }
    }

    #[tokio::test]
    async fn without_apples_usb_service_there_are_no_iphones() {
        let nowhere = format!("127.0.0.1:{}", free_port().await);
        let iphones = Iphones::through(Usbmuxd::parse(&nowhere).unwrap(), 8000, 8001);
        iphones.poll().await;
        assert!(iphones.list().is_empty());
    }

    #[test]
    fn apples_usb_service_can_be_somewhere_else() {
        assert_eq!(Usbmuxd::parse("127.0.0.1:27015"), Some(Usbmuxd::Tcp("127.0.0.1:27015".to_owned())));
        #[cfg(unix)]
        assert_eq!(Usbmuxd::parse("UNIX:/tmp/usbmuxd"), Some(Usbmuxd::Unix("/tmp/usbmuxd".into())));
        #[cfg(not(unix))]
        assert_eq!(Usbmuxd::parse("UNIX:/tmp/usbmuxd"), None);
        assert_eq!(Usbmuxd::parse("UNIX:"), None);
        assert_eq!(Usbmuxd::parse(""), None);
    }
}
