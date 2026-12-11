//! Files moving between the phone and the dev server.
//!
//! The app runs on the laptop, so a file the phone's native code makes, such as a photo just
//! taken, is uploaded before the event or result that names it goes back, and named by its path on
//! the laptop. Only those: files in the folders native code makes them in, which a call didn't
//! name itself. A call that names a file of the app's carries an address to download it from, and
//! the native code gets the downloaded copy.
//!
//! Each file streams, either way, up to [`MAX_FILE`], within [`TRANSFER_TIME`], [`AT_ONCE`] at a
//! time; one that doesn't make it leaves nothing behind.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use laranative_dev_protocol::{ConnectLink, FILES_PATH, replace_strings, strings};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::sync::Semaphore;
use url::Url;

/// The largest file the dev server may send the phone, as the largest the phone may send it.
const MAX_FILE: u64 = 512 * 1024 * 1024;
/// How long one file may take to move, either way: the largest, at a few megabytes a second.
const TRANSFER_TIME: Duration = Duration::from_secs(120);
/// How many files move at once: the rest wait their turn.
const AT_ONCE: usize = 4;
/// The most of a response's headers the phone reads.
const MAX_HEAD: usize = 16 * 1024;
/// The most of the dev server's answer to an upload the phone reads: a path, as JSON.
const MAX_ANSWER: u64 = 64 * 1024;

/// The phone's transfers to and from the dev server.
static TRANSFERS: LazyLock<Transfers> = LazyLock::new(|| Transfers::new(AT_ONCE, MAX_FILE, TRANSFER_TIME));

/// Files moving to and from the dev server: how many at once, how large, and how long each may take.
struct Transfers {
    turns: Semaphore,
    largest: u64,
    time: Duration,
}

impl Transfers {
    fn new(at_once: usize, largest: u64, time: Duration) -> Self {
        Self { turns: Semaphore::new(at_once), largest, time }
    }

    /// Download `url` to `to`, once it's this file's turn: all of it, or nothing.
    async fn download(&self, url: &str, to: &Path) -> Result<(), String> {
        let _turn = self.turns.acquire().await.map_err(|error| error.to_string())?;
        let partial = Partial(Some(to.to_owned()));
        tokio::time::timeout(self.time, self.receive(url, to))
            .await
            .unwrap_or_else(|_| Err(format!("the download took longer than {}s", self.time.as_secs())))?;
        partial.keep();
        Ok(())
    }

    async fn receive(&self, url: &str, to: &Path) -> Result<(), String> {
        let url = Url::parse(url).map_err(|error| error.to_string())?;
        let mut stream = connect(&url).await?;
        let request = format!("GET {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n", url.path(), host(&url));
        stream.write_all(request.as_bytes()).await.map_err(|error| error.to_string())?;

        let (head, body) = read_head(&mut stream).await?;
        if head.status != 200 {
            return Err(format!("the dev server answered {}", head.status));
        }
        if head.length.is_some_and(|length| length > self.largest) {
            return Err(self.too_large());
        }
        if let Some(parent) = to.parent() {
            tokio::fs::create_dir_all(parent).await.map_err(|error| error.to_string())?;
        }
        let mut file = tokio::fs::File::create(to).await.map_err(|error| error.to_string())?;
        let mut written = body.len() as u64;
        if written > self.largest {
            return Err(self.too_large());
        }
        file.write_all(&body).await.map_err(|error| error.to_string())?;
        let mut buffer = vec![0u8; 64 * 1024];
        loop {
            let read = stream.read(&mut buffer).await.map_err(|error| error.to_string())?;
            if read == 0 {
                break;
            }
            written += read as u64;
            if written > self.largest {
                return Err(self.too_large());
            }
            file.write_all(&buffer[..read]).await.map_err(|error| error.to_string())?;
        }
        if head.length.is_some_and(|length| length != written) {
            return Err("the download was cut short".to_owned());
        }
        file.flush().await.map_err(|error| error.to_string())
    }

    /// Upload `file` to the dev server, once it's this file's turn, and return its path there.
    async fn upload(&self, link: &ConnectLink, file: &Path) -> Result<String, String> {
        let _turn = self.turns.acquire().await.map_err(|error| error.to_string())?;
        tokio::time::timeout(self.time, self.send(link, file))
            .await
            .unwrap_or_else(|_| Err(format!("the upload took longer than {}s", self.time.as_secs())))
    }

    async fn send(&self, link: &ConnectLink, file: &Path) -> Result<String, String> {
        let name = file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let mut url = link.url.clone();
        url.set_path(FILES_PATH);
        url.query_pairs_mut().clear().append_pair("token", &link.token).append_pair("name", &name);

        // A piece at a time, rather than the whole file in memory...
        let mut source = tokio::fs::File::open(file).await.map_err(|error| error.to_string())?;
        let length = source.metadata().await.map_err(|error| error.to_string())?.len();
        if length > self.largest {
            return Err(format!("files from the phone may be up to {} MB", self.largest / 1024 / 1024));
        }
        let mut stream = connect(&url).await?;
        let request = format!(
            "POST {}?{} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/octet-stream\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n",
            url.path(),
            url.query().unwrap_or_default(),
            host(&url),
        );
        stream.write_all(request.as_bytes()).await.map_err(|error| error.to_string())?;
        let sent =
            tokio::io::copy(&mut (&mut source).take(length), &mut stream).await.map_err(|error| error.to_string())?;
        if sent != length {
            return Err("the file got shorter as it was sent".to_owned());
        }

        let (head, body) = read_head(&mut stream).await?;
        let body = read_up_to(&mut stream, body, MAX_ANSWER).await?;
        if head.status != 200 {
            return Err(format!("the dev server answered {}: {}", head.status, String::from_utf8_lossy(&body)));
        }
        let answer: Value = serde_json::from_slice(&body).map_err(|error| error.to_string())?;
        answer["path"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| "the dev server didn't say where it kept the file".to_owned())
    }

    fn too_large(&self) -> String {
        format!("files from the dev server may be up to {} MB", self.largest / 1024 / 1024)
    }
}

/// A file on its way: removed when this is dropped, as when the transfer fails or is stopped,
/// unless it's [kept](Self::keep).
struct Partial(Option<PathBuf>);

impl Partial {
    fn keep(mut self) {
        self.0 = None;
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Download the files a call names by their address on the dev server into `cache`, and name
/// them by their path here instead.
pub(crate) async fn fetch_offered(link: &ConnectLink, cache: &Path, parameters: &mut Value) {
    let prefix = format!("{}{FILES_PATH}/", link.url.as_str().trim_end_matches('/'));
    let mut fetched = Vec::new();
    for text in strings(parameters).into_iter().filter(|text| text.starts_with(&prefix)) {
        // The name is the dev server's to choose: it stays one plain name, in the cache...
        let name = safe_name(&text.rsplit('/').next().map(decode).unwrap_or_default());
        let id = safe_name(text.trim_start_matches(&prefix).split('/').next().unwrap_or_default());
        let path = cache.join("laranative-dev").join(format!("{id}-{name}"));
        match TRANSFERS.download(&text, &path).await {
            Ok(()) => fetched.push((text, path)),
            Err(error) => tracing::warn!(%error, url = %text, "a file for a native call couldn't be downloaded"),
        }
    }
    replace_strings(parameters, &mut |text| {
        fetched.iter().find(|(url, _)| url == text).map(|(_, path)| path.display().to_string())
    });
}

/// Upload the phone's files an event or result names, and name them by their path on the laptop:
/// those native code made, in one of the folders `made_here` (see [`made_here`]), and not among
/// the strings the call was `given`, so a call can't have a file sent by naming it.
pub(crate) async fn send_local(link: &ConnectLink, made_here: &[PathBuf], given: &[String], value: &mut Value) -> bool {
    let mut sent = Vec::new();
    for text in strings(value).into_iter().filter(|text| !given.contains(text) && is_made_here(text, made_here)) {
        match TRANSFERS.upload(link, Path::new(&text)).await {
            Ok(laptop) => sent.push((text, laptop)),
            Err(error) => {
                tracing::warn!(%error, "a file from the phone couldn't be sent to the dev server");
                return false;
            }
        }
    }
    replace_strings(value, &mut |text| sent.iter().find(|(local, _)| local == text).map(|(_, laptop)| laptop.clone()));
    true
}

/// Read the status of a rebuilding dev server using its existing HTTP endpoint.
/// The dev server's answer to `nonce` at [`laranative_dev_protocol::USB_PATH`], if something
/// answers there in time.
pub(crate) async fn usb_proof(link: &ConnectLink, nonce: &str) -> Option<String> {
    tokio::time::timeout(Duration::from_secs(2), async {
        let mut stream = connect(&link.url).await.ok()?;
        let request = format!(
            "GET {}?nonce={nonce} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
            laranative_dev_protocol::USB_PATH,
            host(&link.url)
        );
        stream.write_all(request.as_bytes()).await.ok()?;
        let (head, body) = read_head(&mut stream).await.ok()?;
        if head.status != 200 {
            return None;
        }
        String::from_utf8(read_up_to(&mut stream, body, 1024).await.ok()?).ok()
    })
    .await
    .ok()
    .flatten()
}

pub(crate) async fn build_status(link: &ConnectLink) -> Option<Value> {
    if link.url.scheme() != "http" || link.token.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    tokio::time::timeout(Duration::from_secs(2), async {
        let mut stream = connect(&link.url).await.ok()?;
        // With the token, the dev server says what's building, or the compiler's errors...
        let request = format!(
            "GET {} HTTP/1.1\r\nHost: {}\r\n{}: {}\r\nConnection: close\r\n\r\n",
            laranative_dev_protocol::STATUS_PATH,
            host(&link.url),
            laranative_dev_protocol::TOKEN_HEADER,
            link.token
        );
        stream.write_all(request.as_bytes()).await.ok()?;
        let (head, body) = read_head(&mut stream).await.ok()?;
        if head.status != 200 {
            return None;
        }
        serde_json::from_slice(&read_up_to(&mut stream, body, 64 * 1024).await.ok()?).ok()
    })
    .await
    .ok()
    .flatten()
}

/// Whether `text` names a file native code made: an absolute path to a regular file in one of the
/// folders `made_here`, once its links and `..`s are followed.
fn is_made_here(text: &str, made_here: &[PathBuf]) -> bool {
    let path = Path::new(text);
    path.is_absolute()
        && path
            .canonicalize()
            .is_ok_and(|path| path.is_file() && made_here.iter().any(|folder| path.starts_with(folder)))
}

/// The folders the phone's native code makes files in, for the app to have: photos, videos,
/// recordings and picked media wait in the cache's `laranative` folder, and picked files in
/// `picked`, in the app's data (Android's `files`, iOS's Application Support). Not LaraNative
/// Dev's own data, its downloads from the dev server, nor anything else on the phone.
pub(crate) fn made_here<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Vec<PathBuf> {
    use tauri::Manager;

    let paths = app.path();
    let caches = [paths.cache_dir(), paths.app_cache_dir()].into_iter().flatten().map(|cache| cache.join("laranative"));
    let data = [paths.data_dir(), paths.app_data_dir()]
        .into_iter()
        .flatten()
        .flat_map(|data| [data.join("picked"), data.join("files/picked")]);
    let mut folders: Vec<PathBuf> = caches.chain(data).filter_map(|folder| folder.canonicalize().ok()).collect();
    folders.sort();
    folders.dedup();
    folders
}

/// The folders a dev server's file calls (`File.Copy`, `File.Move`) may touch: those native code
/// makes files in (`made_here`), and where the dev server's own files are downloaded to, in
/// `cache`. Not LaraNative Dev's own data, such as the servers it's approved.
pub(crate) fn movable(cache: &Path, mut made_here: Vec<PathBuf>) -> Vec<PathBuf> {
    let downloads = cache.join("laranative-dev");
    let _ = std::fs::create_dir_all(&downloads);
    made_here.extend(downloads.canonicalize().ok());
    made_here
}

/// Whether `text`, a path a file call names, stays in `folders`: an absolute path whose links and
/// `..`s, once followed, end there. A file that isn't there yet, as a copy's `to`, is checked by its
/// folder.
pub(crate) fn is_within(text: &str, folders: &[PathBuf]) -> bool {
    let path = Path::new(text);
    if !path.is_absolute() {
        return false;
    }
    let resolved = path.canonicalize().ok().or_else(|| {
        let name = path.file_name()?;
        Some(path.parent()?.canonicalize().ok()?.join(name))
    });
    resolved.is_some_and(|path| folders.iter().any(|folder| path.starts_with(folder)))
}

/// `name` as one plain file name: letters, digits, `.`, `-` and `_`, not starting with `.`.
fn safe_name(name: &str) -> String {
    let name: String =
        name.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '-' }).collect();
    let name = name.trim_start_matches('.');
    if name.is_empty() { "file".to_owned() } else { name.chars().take(120).collect() }
}

async fn connect(url: &Url) -> Result<tokio::net::TcpStream, String> {
    if url.scheme() != "http" {
        return Err("plain file transfers only support http:// dev servers".to_owned());
    }
    let address = (url.host_str().unwrap_or_default().to_owned(), url.port_or_known_default().unwrap_or(80));
    tokio::time::timeout(Duration::from_secs(10), tokio::net::TcpStream::connect(address))
        .await
        .map_err(|_| "the dev server didn't answer".to_owned())?
        .map_err(|error| error.to_string())
}

fn host(url: &Url) -> String {
    match url.port() {
        Some(port) => format!("{}:{port}", url.host_str().unwrap_or_default()),
        None => url.host_str().unwrap_or_default().to_owned(),
    }
}

/// What the phone reads of a response's headers.
struct Head {
    status: u16,
    /// Its `Content-Length`, if it gave one.
    length: Option<u64>,
}

/// The response's headers, up to [`MAX_HEAD`] of them, and what of its body arrived with them.
async fn read_head(stream: &mut (impl AsyncRead + Unpin)) -> Result<(Head, Vec<u8>), String> {
    let mut received = Vec::new();
    let mut buffer = [0u8; 8192];
    loop {
        let read = stream.read(&mut buffer).await.map_err(|error| error.to_string())?;
        if read == 0 {
            return Err("the dev server closed the connection".to_owned());
        }
        received.extend_from_slice(&buffer[..read]);
        if let Some(end) = received.windows(4).position(|window| window == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&received[..end]).into_owned();
            let status = head.split_whitespace().nth(1).and_then(|status| status.parse().ok()).unwrap_or(0);
            let length = head.lines().skip(1).find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.trim().eq_ignore_ascii_case("content-length").then(|| value.trim().parse().ok()).flatten()
            });
            return Ok((Head { status, length }, received[end + 4..].to_vec()));
        }
        if received.len() > MAX_HEAD {
            return Err("the dev server's headers were too long".to_owned());
        }
    }
}

/// The rest of a response's body after `body`, which came with its headers, up to `most` bytes.
async fn read_up_to(stream: &mut (impl AsyncRead + Unpin), mut body: Vec<u8>, most: u64) -> Result<Vec<u8>, String> {
    let room = (most + 1).saturating_sub(body.len() as u64);
    stream.take(room).read_to_end(&mut body).await.map_err(|error| error.to_string())?;
    if body.len() as u64 > most {
        return Err(format!("the dev server's answer was longer than {most} bytes"));
    }
    Ok(body)
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && let Some(byte) = text.get(index + 1..index + 3).and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            decoded.push(byte);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// Where downloaded files go: the app's cache.
pub(crate) fn cache_dir<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> PathBuf {
    use tauri::Manager;
    app.path().app_cache_dir().unwrap_or_else(|_| std::env::temp_dir())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    /// A folder in the system's temporary one, for a test, removed after it.
    pub(crate) struct Scratch(PathBuf);

    impl Scratch {
        pub(crate) fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("laranative-dev-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        pub(crate) fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A dev server that takes one request, head and body, and gives `answer`; then closes the
    /// connection, or with `hold`, keeps it open. Whether it was reached, and the request it got.
    struct Laptop {
        url: String,
        reached: Arc<AtomicBool>,
        request: tokio::task::JoinHandle<Vec<u8>>,
    }

    impl Laptop {
        async fn start(answer: Vec<u8>, hold: bool) -> Self {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let reached = Arc::new(AtomicBool::new(false));
            let flag = Arc::clone(&reached);
            let request = tokio::spawn(async move {
                let (mut stream, _) = listener.accept().await.unwrap();
                flag.store(true, Ordering::Release);
                let (head, mut body) = read_head(&mut stream).await.unwrap();
                let length = head.length.unwrap_or(0) as usize;
                while body.len() < length {
                    let mut buffer = vec![0u8; 64 * 1024];
                    let read = stream.read(&mut buffer).await.unwrap();
                    assert!(read > 0, "the phone stopped part way through its request");
                    body.extend_from_slice(&buffer[..read]);
                }
                let _ = stream.write_all(&answer).await;
                if hold {
                    tokio::time::sleep(Duration::from_secs(60)).await;
                }
                body
            });
            Self { url, reached, request }
        }

        fn file(&self) -> String {
            format!("{}{FILES_PATH}/ticket/photo.jpg", self.url)
        }

        fn was_reached(&self) -> bool {
            self.reached.load(Ordering::Acquire)
        }
    }

    fn answer(head: &str, body: &[u8]) -> Vec<u8> {
        let mut answer = format!("HTTP/1.1 200 OK\r\n{head}Connection: close\r\n\r\n").into_bytes();
        answer.extend_from_slice(body);
        answer
    }

    async fn eventually(condition: impl Fn() -> bool) {
        for _ in 0..500 {
            if condition() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the condition never held");
    }

    #[tokio::test]
    async fn a_download_arrives_whole() {
        let folder = Scratch::new("download-whole");
        let to = folder.path().join("laranative-dev/ticket-photo.jpg");
        let laptop = Laptop::start(answer("Content-Length: 5\r\n", b"hello"), false).await;
        Transfers::new(1, 1024, Duration::from_secs(10)).download(&laptop.file(), &to).await.unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"hello");
    }

    #[tokio::test]
    async fn a_download_that_goes_wrong_leaves_nothing_behind() {
        let folder = Scratch::new("download-wrong");
        let transfers = Transfers::new(4, 10, Duration::from_millis(500));
        let cases = [
            // Longer than the phone takes, as it says...
            (answer("Content-Length: 1000\r\n", b"12345"), false, "up to"),
            // ...or as it turns out...
            (answer("", &[b'x'; 50]), false, "up to"),
            // ...shorter than it said...
            (answer("Content-Length: 8\r\n", b"12345"), false, "cut short"),
            // ...slower than the phone waits for...
            (answer("Content-Length: 8\r\n", b"12345"), true, "longer than"),
            // ...or headers without end...
            (
                format!("HTTP/1.1 200 OK\r\n{}", "X-Padding: aaaaaaaaaaaaaaaa\r\n".repeat(2000)).into_bytes(),
                true,
                "too long",
            ),
        ];
        for (index, (answer, hold, expected)) in cases.into_iter().enumerate() {
            let to = folder.path().join(format!("laranative-dev/{index}-photo.jpg"));
            let laptop = Laptop::start(answer, hold).await;
            let error = transfers.download(&laptop.file(), &to).await.unwrap_err();
            assert!(error.contains(expected), "{index}: {error}");
            assert!(!to.exists(), "{index}: a part of the file was left behind");
            laptop.request.abort();
        }
    }

    #[tokio::test]
    async fn a_download_stopped_part_way_leaves_nothing_behind() {
        let folder = Scratch::new("download-stopped");
        let to = folder.path().join("laranative-dev/ticket-photo.jpg");
        let laptop = Laptop::start(answer("Content-Length: 1000\r\n", b"12345"), true).await;
        let transfers = Arc::new(Transfers::new(1, 1024, Duration::from_secs(60)));
        let (file, path) = (laptop.file(), to.clone());
        let download = tokio::spawn(async move { transfers.download(&file, &path).await });
        eventually(|| to.exists()).await;
        // As when the call it was for stops, with its connection...
        download.abort();
        let _ = download.await;
        assert!(!to.exists());
    }

    #[tokio::test]
    async fn an_upload_streams_the_file_and_reads_only_so_much_of_the_answer() {
        let folder = Scratch::new("upload");
        let video = folder.path().join("video.mp4");
        let bytes: Vec<u8> = (0..300_000u32).map(|index| (index % 251) as u8).collect();
        std::fs::write(&video, &bytes).unwrap();
        let transfers = Transfers::new(1, 1024 * 1024, Duration::from_secs(10));

        let laptop = Laptop::start(answer("", br#"{"path":"/laptop/storage/video.mp4"}"#), false).await;
        let link = ConnectLink::new(laptop.url.parse().unwrap(), "token");
        assert_eq!(transfers.upload(&link, &video).await.unwrap(), "/laptop/storage/video.mp4");
        assert_eq!(laptop.request.await.unwrap(), bytes, "the laptop got the whole file");

        // An answer far longer than a path is refused, rather than read...
        let mut long = br#"{"path":""#.to_vec();
        long.extend(std::iter::repeat_n(b'a', 1024 * 1024));
        let laptop = Laptop::start(answer("", &long), false).await;
        let link = ConnectLink::new(laptop.url.parse().unwrap(), "token");
        let error = transfers.upload(&link, &video).await.unwrap_err();
        assert!(error.contains("longer than"), "{error}");
    }

    #[tokio::test]
    async fn a_file_larger_than_the_laptop_takes_isnt_sent() {
        let folder = Scratch::new("upload-large");
        let video = folder.path().join("video.mp4");
        std::fs::write(&video, [0u8; 20]).unwrap();
        let laptop = Laptop::start(answer("", b"{}"), false).await;
        let link = ConnectLink::new(laptop.url.parse().unwrap(), "token");
        let error = Transfers::new(1, 10, Duration::from_secs(10)).upload(&link, &video).await.unwrap_err();
        assert!(error.contains("up to"), "{error}");
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!laptop.was_reached());
    }

    #[tokio::test]
    async fn files_wait_their_turn() {
        let folder = Scratch::new("turns");
        let to = folder.path().join("laranative-dev/ticket-photo.jpg");
        let laptop = Laptop::start(answer("Content-Length: 5\r\n", b"hello"), false).await;
        let transfers = Arc::new(Transfers::new(1, 1024, Duration::from_secs(10)));
        let turn = transfers.turns.acquire().await.unwrap();

        let (waiting, file, path) = (Arc::clone(&transfers), laptop.file(), to.clone());
        let download = tokio::spawn(async move { waiting.download(&file, &path).await });
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(!laptop.was_reached(), "another file was moving");
        drop(turn);
        download.await.unwrap().unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"hello");
    }

    #[test]
    fn file_calls_stay_in_the_folders_native_code_makes_files_in() {
        let root = std::env::temp_dir().join(format!("laranative-dev-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let made = root.join("cache/laranative");
        let own = root.join("data");
        std::fs::create_dir_all(&made).unwrap();
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(made.join("photo.jpg"), "jpeg").unwrap();
        std::fs::write(own.join("approvals.json"), "{}").unwrap();
        let folders = vec![made.canonicalize().unwrap()];
        let text = |path: PathBuf| path.display().to_string();

        assert!(is_within(&text(made.join("photo.jpg")), &folders));
        assert!(is_within(&text(made.join("copy.jpg")), &folders), "a copy's new name, in the folder");
        assert!(!is_within(&text(own.join("approvals.json")), &folders));
        assert!(!is_within(&text(made.join("../../data/approvals.json")), &folders), "no climbing out");
        assert!(!is_within(&text(made.join("..")), &folders));
        assert!(!is_within("approvals.json", &folders), "a relative path is the app's own data");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(own.join("approvals.json"), made.join("link.json")).unwrap();
            assert!(!is_within(&text(made.join("link.json")), &folders), "nor through a link");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_name_from_the_dev_server_stays_in_the_cache() {
        let cache = Path::new("/data/user/0/com.laranative.dev/cache");
        for name in ["../../files/database.sqlite", "..%2F..%2Fx", "/etc/passwd", "a/../../b", "..", ""] {
            let safe = safe_name(&decode(name));
            assert!(!safe.contains('/') && !safe.starts_with('.') && !safe.is_empty(), "{name}: {safe}");
            let path = cache.join("laranative-dev").join(format!("ticket-{safe}"));
            assert_eq!(path.parent(), Some(cache.join("laranative-dev").as_path()), "{name}");
        }
        assert_eq!(safe_name("photo 1.jpg"), "photo-1.jpg");
    }

    #[tokio::test]
    async fn plain_transfers_refuse_https_urls() {
        let url = Url::parse("https://127.0.0.1:443/_native/dev/files").unwrap();
        let error = connect(&url).await.unwrap_err();
        assert!(error.contains("http://"), "{error}");
    }

    #[test]
    fn only_files_native_code_made_are_sent() {
        let root = std::env::temp_dir().join(format!("laranative-dev-made-{}", std::process::id()));
        let camera = root.join("cache/laranative/camera");
        let data = root.join("files");
        std::fs::create_dir_all(&camera).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let photo = camera.join("photo.jpg");
        let database = data.join("database.sqlite");
        std::fs::write(&photo, "jpeg").unwrap();
        std::fs::write(&database, "sqlite").unwrap();
        let made_here = vec![root.join("cache/laranative").canonicalize().unwrap()];

        assert!(is_made_here(photo.to_str().unwrap(), &made_here));
        // ...not LaraNative Dev's own data, even by way of `..`, nor a folder, nor what isn't there...
        assert!(!is_made_here(database.to_str().unwrap(), &made_here));
        let around = camera.join("../../../files/database.sqlite");
        assert!(!is_made_here(around.to_str().unwrap(), &made_here));
        assert!(!is_made_here(camera.to_str().unwrap(), &made_here));
        assert!(!is_made_here(camera.join("gone.jpg").to_str().unwrap(), &made_here));
        assert!(!is_made_here("photo.jpg", &made_here));
        #[cfg(unix)]
        {
            let link = camera.join("link.jpg");
            std::os::unix::fs::symlink(&database, &link).unwrap();
            assert!(!is_made_here(link.to_str().unwrap(), &made_here));
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
