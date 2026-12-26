//! Files moving between the laptop and the phone while developing.
//!
//! The app runs on the laptop and its native calls run on the phone, so a file one names the
//! other can't open: a photo the phone just took, a file the app shares. Calls that name a file in
//! the app's directory get an address the phone downloads it from instead; LaraNative Dev uploads
//! the phone's files that events and results name, and gets their path on the laptop back.
//!
//! Each file streams, either way, up to [`MAX_FILE`], within [`TRANSFER_TIME`], [`AT_ONCE`] at a
//! time. An address to download from is good for one download, within [`TICKET_LIFE`]; an upload
//! that doesn't make it leaves nothing behind.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use futures_util::StreamExt;
use laranative_dev_protocol::{FILES_PATH, replace_strings};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot};
use url::Url;

/// The largest file that moves either way: a few minutes of video.
const MAX_FILE: u64 = 512 * 1024 * 1024;
/// How long one file may take to move, either way: the largest, at a few megabytes a second.
const TRANSFER_TIME: Duration = Duration::from_secs(120);
/// How many files may move at once. LaraNative Dev moves fewer, so it never meets this.
const AT_ONCE: usize = 8;
/// How long a file offered to the phone stays offered: the phone downloads it as the call that
/// names it arrives.
const TICKET_LIFE: Duration = Duration::from_secs(10 * 60);

pub(crate) struct Files {
    /// The app's directory: only files inside it are offered to the phone.
    app_dir: PathBuf,
    /// Where files from the phone are kept.
    received: PathBuf,
    /// The app's address, which the phone downloads from.
    base: String,
    offered: Mutex<HashMap<String, Ticket>>,
    ids: AtomicU64,
    limits: Limits,
    turns: Arc<Semaphore>,
}

/// How large a file may be, how long it may take, and how long an offer lasts.
#[derive(Debug, Clone, Copy)]
struct Limits {
    largest: u64,
    time: Duration,
    ticket_life: Duration,
}

/// A file offered to the phone, until a moment.
struct Ticket {
    path: PathBuf,
    until: Instant,
}

/// Why a file didn't move, with the status that says so.
pub(crate) type Refusal = (http::StatusCode, String);

impl Files {
    pub(crate) fn new(app_dir: PathBuf, base: &Url) -> Self {
        let app_dir = app_dir.canonicalize().unwrap_or(app_dir);
        Self {
            received: app_dir.join("storage/app/laranative-dev"),
            app_dir,
            base: base.as_str().trim_end_matches('/').to_owned(),
            offered: Mutex::new(HashMap::new()),
            ids: AtomicU64::new(1),
            limits: Limits { largest: MAX_FILE, time: TRANSFER_TIME, ticket_life: TICKET_LIFE },
            turns: Arc::new(Semaphore::new(AT_ONCE)),
        }
    }

    /// Replace paths to the app's files in a call's parameters with the addresses the phone
    /// downloads them from.
    pub(crate) fn offer(&self, parameters: &mut Value) {
        let mut offered = self.offered.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        offered.retain(|_, ticket| ticket.until > now);
        replace_strings(parameters, &mut |text| {
            // (Laravel's own base path is `.` here, where on a phone it's the whole of it, so that's
            // what paths made from it start with. Any other text is only text.)
            let path = Path::new(text);
            if !path.is_absolute() && !path.starts_with(".") {
                return None;
            }
            let path = self.app_dir.join(path);
            let path = path.canonicalize().ok().filter(|path| path.is_file() && path.starts_with(&self.app_dir))?;
            let name = path.file_name()?.to_string_lossy().into_owned();
            // The URL is a capability for this file alone, for one download, for a while. It does
            // not carry the pairing token.
            let mut ticket = [0u8; 16];
            getrandom::fill(&mut ticket).ok()?;
            let id = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(ticket);
            offered.insert(id.clone(), Ticket { path, until: now + self.limits.ticket_life });
            Some(format!("{}{FILES_PATH}/{id}/{}", self.base, encode(&name)))
        });
    }

    /// The file offered as `id`, while it's on offer.
    pub(crate) fn offered(&self, id: &str) -> Option<PathBuf> {
        let mut offered = self.offered.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        offered.retain(|_, ticket| ticket.until > now);
        offered.get(id).map(|ticket| ticket.path.clone())
    }

    /// Send the file offered as `id`, a piece at a time: once it's all gone, its offer is over.
    pub(crate) async fn send(self: &Arc<Self>, id: &str) -> Response {
        let Some(path) = self.offered(id) else {
            let message = "That file wasn't offered to the phone, or its offer is over.";
            return (http::StatusCode::NOT_FOUND, message).into_response();
        };
        let turn = match self.turn() {
            Ok(turn) => turn,
            Err(refusal) => return refusal.into_response(),
        };
        let Ok(mut file) = tokio::fs::File::open(&path).await else {
            return (http::StatusCode::NOT_FOUND, "That offered file is no longer available.").into_response();
        };
        let length = file.metadata().await.map(|metadata| metadata.len()).unwrap_or(u64::MAX);
        if length > self.limits.largest {
            let message = format!("Files for the phone may be up to {} MB.", self.limits.largest / 1024 / 1024);
            return (http::StatusCode::PAYLOAD_TOO_LARGE, message).into_response();
        }

        // Read as the phone takes it, until the file's done or its time is up. (The body's stream
        // isn't asked for more while the phone isn't reading, so the time is kept apart from it.)
        let (pieces, body) = mpsc::channel::<std::io::Result<bytes::Bytes>>(2);
        let (done, outcome) = oneshot::channel::<Result<(), String>>();
        let (files, id, time) = (Arc::clone(self), id.to_owned(), self.limits.time);
        tokio::spawn(async move {
            let sent = tokio::time::timeout(time, async {
                let mut sent = 0u64;
                let mut buffer = vec![0u8; 64 * 1024];
                while sent < length {
                    let room = usize::try_from(length - sent).unwrap_or(usize::MAX).min(buffer.len());
                    let read = file.read(&mut buffer[..room]).await.map_err(|error| error.to_string())?;
                    if read == 0 {
                        return Err("the file got shorter as it was sent".to_owned());
                    }
                    sent += read as u64;
                    if pieces.send(Ok(bytes::Bytes::copy_from_slice(&buffer[..read]))).await.is_err() {
                        return Err("the phone went away".to_owned());
                    }
                }
                Ok(())
            })
            .await
            .unwrap_or_else(|_| Err(format!("the download took longer than {}s", time.as_secs())));
            if sent.is_ok() {
                files.taken(&id);
            }
            drop(turn);
            let _ = done.send(sent);
            drop(pieces);
        });
        // The pieces, then whether they were the whole file: a download that didn't finish ends in
        // an error, so the phone can't take it for the whole file...
        let body = futures_util::stream::unfold((body, Some(outcome)), |(mut body, outcome)| async move {
            if let Some(piece) = body.recv().await {
                return Some((piece, (body, outcome)));
            }
            match outcome?.await {
                Ok(Ok(())) => None,
                Ok(Err(reason)) => Some((Err(std::io::Error::other(reason)), (body, None))),
                Err(_) => Some((Err(std::io::Error::other("the download stopped")), (body, None))),
            }
        });
        (
            [
                (http::header::CONTENT_TYPE, http::HeaderValue::from_static("application/octet-stream")),
                (http::header::CACHE_CONTROL, http::HeaderValue::from_static("no-store")),
                (http::header::CONTENT_LENGTH, http::HeaderValue::from(length)),
            ],
            axum::body::Body::from_stream(body),
        )
            .into_response()
    }

    /// The file offered as `id` has gone to the phone: its offer is over.
    fn taken(&self, id: &str) {
        self.offered.lock().unwrap_or_else(PoisonError::into_inner).remove(id);
    }

    /// Keep a file the phone sent, named `name`, and return its path here: all of it, or nothing.
    pub(crate) async fn receive(&self, name: &str, body: axum::body::Body) -> Result<PathBuf, Refusal> {
        let _turn = self.turn()?;
        let unprocessable = |error: String| (http::StatusCode::UNPROCESSABLE_ENTITY, error);
        tokio::fs::create_dir_all(&self.received).await.map_err(|error| unprocessable(error.to_string()))?;
        let name: String = name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '-' })
            .collect();
        let name = name.trim_start_matches('.');
        let path = self.received.join(format!(
            "{}-{}",
            self.ids.fetch_add(1, Ordering::Relaxed),
            if name.is_empty() { "file" } else { name }
        ));

        let partial = Partial(Some(path.clone()));
        let largest = self.limits.largest;
        let written = tokio::time::timeout(self.limits.time, async {
            let mut file = tokio::fs::File::create(&path).await.map_err(|error| unprocessable(error.to_string()))?;
            let mut stream = body.into_data_stream();
            let mut written = 0u64;
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.map_err(|error| unprocessable(error.to_string()))?;
                written += chunk.len() as u64;
                if written > largest {
                    let message = format!("files from the phone may be up to {} MB", largest / 1024 / 1024);
                    return Err((http::StatusCode::PAYLOAD_TOO_LARGE, message));
                }
                file.write_all(&chunk).await.map_err(|error| unprocessable(error.to_string()))?;
            }
            file.flush().await.map_err(|error| unprocessable(error.to_string()))
        })
        .await;
        match written {
            Ok(Ok(())) => {
                partial.keep();
                Ok(path)
            }
            Ok(Err(refusal)) => Err(refusal),
            Err(_) => Err((
                http::StatusCode::REQUEST_TIMEOUT,
                format!("the upload took longer than {}s", self.limits.time.as_secs()),
            )),
        }
    }

    /// A turn to move a file, while fewer than [`AT_ONCE`] are moving.
    fn turn(&self) -> Result<OwnedSemaphorePermit, Refusal> {
        Arc::clone(&self.turns).try_acquire_owned().map_err(|_| {
            let message = "The dev server is moving as many files as it takes at once. Try again in a moment.";
            (http::StatusCode::SERVICE_UNAVAILABLE, message.to_owned())
        })
    }
}

/// A file on its way: removed when this is dropped, as when the upload fails or the phone goes
/// away, unless it's [kept](Self::keep).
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

/// `name` as one segment of a URL path.
fn encode(name: &str) -> String {
    name.bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_') {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(app: &Path, limits: Limits, at_once: usize) -> Arc<Files> {
        let mut files = Files::new(app.to_owned(), &"http://preview.test:8000".parse().unwrap());
        files.limits = limits;
        files.turns = Arc::new(Semaphore::new(at_once));
        Arc::new(files)
    }

    const LIMITS: Limits = Limits { largest: 1024 * 1024, time: Duration::from_secs(10), ticket_life: TICKET_LIFE };

    /// A file in the app, and the id it's offered to the phone as.
    fn offer(files: &Files, app: &Path, name: &str, contents: &[u8]) -> String {
        let path = app.join("storage/app").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, contents).unwrap();
        let mut parameters = serde_json::json!({ "path": path });
        files.offer(&mut parameters);
        parameters["path"].as_str().unwrap().split('/').rev().nth(1).unwrap().to_owned()
    }

    fn received(app: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(app.join("storage/app/laranative-dev"))
            .map(|entries| entries.map(|entry| entry.unwrap().path()).collect())
            .unwrap_or_default()
    }

    /// A body that sends `first`, then waits for good.
    fn stalled(first: &'static [u8]) -> axum::body::Body {
        let stream = futures_util::stream::iter([Ok::<_, std::io::Error>(bytes::Bytes::from_static(first))])
            .chain(futures_util::stream::pending());
        axum::body::Body::from_stream(stream)
    }

    #[test]
    fn only_the_apps_own_files_are_offered() {
        let app = tempfile::tempdir().unwrap();
        let photo = app.path().join("storage/app/photo 1.jpg");
        std::fs::create_dir_all(photo.parent().unwrap()).unwrap();
        std::fs::write(&photo, "jpeg").unwrap();
        let outside = tempfile::NamedTempFile::new().unwrap();

        let files = Files::new(app.path().to_owned(), &"http://preview.test:8000".parse().unwrap());
        let mut parameters = serde_json::json!({
            "path": photo, "other": outside.path(), "text": "/not/a/file", "photo": "storage/app/photo 1.jpg",
            "from the base path": "./storage/app/photo 1.jpg", "above": "./../photo 1.jpg",
        });
        files.offer(&mut parameters);

        let url = parameters["path"].as_str().unwrap();
        assert!(
            url.starts_with("http://preview.test:8000/_native/dev/files/") && url.ends_with("/photo%201.jpg"),
            "{url}"
        );
        let id = url.split('/').rev().nth(1).unwrap();
        let ticket = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(id).unwrap();
        assert_eq!(ticket.len(), 16);
        assert_eq!(files.offered(id).unwrap(), photo.canonicalize().unwrap());
        let mut repeated = serde_json::json!(photo);
        files.offer(&mut repeated);
        assert_ne!(repeated, parameters["path"]);
        assert_eq!(parameters["other"], serde_json::json!(outside.path()));
        assert_eq!(parameters["text"], "/not/a/file");
        assert_eq!(parameters["photo"], "storage/app/photo 1.jpg");
        assert_eq!(parameters["above"], "./../photo 1.jpg");
        let url = parameters["from the base path"].as_str().unwrap();
        assert_eq!(files.offered(url.split('/').rev().nth(1).unwrap()).unwrap(), photo.canonicalize().unwrap());
    }

    #[tokio::test]
    async fn an_offered_file_streams_to_the_phone_once() {
        let app = tempfile::tempdir().unwrap();
        let files = files(app.path(), LIMITS, 2);
        let video: Vec<u8> = (0..300_000u32).map(|index| (index % 251) as u8).collect();
        let id = offer(&files, app.path(), "video.mp4", &video);

        let response = files.send(&id).await;
        assert_eq!(response.status(), http::StatusCode::OK);
        assert_eq!(response.headers()[http::header::CONTENT_LENGTH], "300000");
        let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert_eq!(body.as_ref(), video.as_slice());

        // Once it's all gone, its address is good for nothing...
        assert!(files.offered(&id).is_none());
        assert_eq!(files.send(&id).await.status(), http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn an_offer_runs_out() {
        let app = tempfile::tempdir().unwrap();
        let files = files(app.path(), Limits { ticket_life: Duration::from_millis(100), ..LIMITS }, 2);
        let id = offer(&files, app.path(), "photo.jpg", b"jpeg");
        assert!(files.offered(&id).is_some());
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(files.offered(&id).is_none());
        assert_eq!(files.send(&id).await.status(), http::StatusCode::NOT_FOUND);
        // ...and offers that ran out aren't kept...
        offer(&files, app.path(), "another.jpg", b"jpeg");
        assert_eq!(files.offered.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_file_too_large_for_the_phone_isnt_sent() {
        let app = tempfile::tempdir().unwrap();
        let files = files(app.path(), Limits { largest: 10, ..LIMITS }, 2);
        let id = offer(&files, app.path(), "video.mp4", &[0u8; 20]);
        assert_eq!(files.send(&id).await.status(), http::StatusCode::PAYLOAD_TOO_LARGE);
    }

    #[tokio::test]
    async fn a_download_the_phone_stops_taking_ends_in_time() {
        let app = tempfile::tempdir().unwrap();
        let files = files(app.path(), Limits { time: Duration::from_millis(200), ..LIMITS }, 1);
        let id = offer(&files, app.path(), "video.mp4", &vec![7u8; 512 * 1024]);
        // The phone takes the start, and no more...
        let response = files.send(&id).await;
        assert_eq!(response.status(), http::StatusCode::OK);
        tokio::time::sleep(Duration::from_millis(400)).await;
        // ...so its time ran out: its turn is free, and the file is still on offer, to try again...
        let mut body = response.into_body().into_data_stream();
        let mut failed = false;
        while let Some(piece) = body.next().await {
            if piece.is_err() {
                failed = true;
                break;
            }
        }
        assert!(failed, "the download ended as though it were whole");
        assert!(files.turn().is_ok());
        assert!(files.offered(&id).is_some());
    }

    #[tokio::test]
    async fn the_phones_files_are_kept_in_storage() {
        let app = tempfile::tempdir().unwrap();
        let files = Files::new(app.path().to_owned(), &"http://preview.test:8000".parse().unwrap());
        let path = files.receive("../IMG_0001.jpg", axum::body::Body::from("jpeg")).await.unwrap();
        assert!(
            path.starts_with(app.path().canonicalize().unwrap().join("storage/app/laranative-dev")),
            "{}",
            path.display()
        );
        assert!(path.file_name().unwrap().to_string_lossy().ends_with("IMG_0001.jpg"));
        assert_eq!(std::fs::read_to_string(path).unwrap(), "jpeg");
    }

    #[tokio::test]
    async fn an_upload_that_goes_wrong_leaves_nothing_behind() {
        let app = tempfile::tempdir().unwrap();
        let files = files(app.path(), Limits { largest: 10, time: Duration::from_millis(200), ..LIMITS }, 2);

        // Larger than the laptop takes...
        let (status, _) = files.receive("video.mp4", axum::body::Body::from(vec![0u8; 20])).await.unwrap_err();
        assert_eq!(status, http::StatusCode::PAYLOAD_TOO_LARGE);
        // ...cut off part way...
        let broken = futures_util::stream::iter([
            Ok(bytes::Bytes::from_static(b"12345")),
            Err(std::io::Error::other("the phone went away")),
        ]);
        let (status, _) = files.receive("photo.jpg", axum::body::Body::from_stream(broken)).await.unwrap_err();
        assert_eq!(status, http::StatusCode::UNPROCESSABLE_ENTITY);
        // ...slower than the laptop waits for...
        let (status, _) = files.receive("photo.jpg", stalled(b"12345")).await.unwrap_err();
        assert_eq!(status, http::StatusCode::REQUEST_TIMEOUT);
        // ...or stopped, as when the phone's connection closes...
        let stopped = tokio::time::timeout(Duration::from_millis(50), files.receive("photo.jpg", stalled(b"12"))).await;
        assert!(stopped.is_err());

        assert_eq!(received(app.path()), Vec::<PathBuf>::new());
    }

    #[tokio::test]
    async fn only_so_many_files_move_at_once() {
        let app = tempfile::tempdir().unwrap();
        let files = files(app.path(), LIMITS, 1);
        let moving = Arc::clone(&files);
        let upload = tokio::spawn(async move { moving.receive("first.jpg", stalled(b"12345")).await });
        tokio::time::sleep(Duration::from_millis(100)).await;

        let (status, _) = files.receive("second.jpg", axum::body::Body::from("jpeg")).await.unwrap_err();
        assert_eq!(status, http::StatusCode::SERVICE_UNAVAILABLE);
        let id = offer(&files, app.path(), "photo.jpg", b"jpeg");
        assert_eq!(files.send(&id).await.status(), http::StatusCode::SERVICE_UNAVAILABLE);

        // Once the first is done, there's room again, and nothing of it is left...
        upload.abort();
        let _ = upload.await;
        assert_eq!(received(app.path()), Vec::<PathBuf>::new());
        assert!(files.receive("third.jpg", axum::body::Body::from("jpeg")).await.is_ok());
    }
}
