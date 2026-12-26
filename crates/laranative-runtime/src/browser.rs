//! The browser, as far as the application is concerned: it keeps the cookies, says which requests
//! came from the app's own pages, follows the redirects webviews can't, and turns native screens
//! into what asked for them.
//!
//! The app's webview uses it, and so do native screens. In development the dev server serves
//! pages through it too, so the app behaves there as it does on the phone.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::Bytes;
use http::header::{COOKIE, HOST, ORIGIN, REFERER, SET_COOKIE};
use http::{HeaderValue, Request, Response, Uri};

use crate::backend::Backend;
use crate::cookies::CookieJar;
use crate::screens;

/// Says where a native screen's request ended up, as the path it was answered for.
pub(crate) const LOCATION_HEADER: &str = "x-laranative-location";

/// Says that a native screen's request was redirected, even to where it started.
pub(crate) const REDIRECTED_HEADER: &str = "x-laranative-redirected";

pub(crate) struct Browser {
    backend: Arc<dyn Backend>,
    origin: String,
    host: HeaderValue,
    cookies: CookieJar,
    /// Whether the webview reaches it over real HTTP, as from the dev server, and so follows
    /// redirects by itself.
    over_http: bool,
    /// A page a native screen already fetched, which the webview gets when it loads it next.
    kept: Mutex<Option<Kept>>,
    /// An update over the air the application is running for the first time.
    #[cfg(feature = "updates")]
    trial: Option<Arc<crate::updates::Trial>>,
}

/// A page kept for the webview: `response`, fetched for `path`, until `until`.
struct Kept {
    path: String,
    until: Instant,
    response: Response<Bytes>,
}

/// How long a kept page waits for the webview to load it.
const KEPT_FOR: Duration = Duration::from_secs(30);

impl Browser {
    /// A browser for the application `backend`, served at `origin` (such as
    /// `http://laravel.localhost`), whose host is `host`, keeping its cookies in `cookies`.
    pub(crate) fn new(backend: Arc<dyn Backend>, origin: String, host: HeaderValue, cookies: CookieJar) -> Self {
        Self {
            backend,
            origin,
            host,
            cookies,
            over_http: false,
            kept: Mutex::new(None),
            #[cfg(feature = "updates")]
            trial: None,
        }
    }

    /// The same, saying of the update `trial` whether what it answers can be shown.
    #[cfg(feature = "updates")]
    pub(crate) fn on_trial(mut self, trial: Option<Arc<crate::updates::Trial>>) -> Self {
        self.trial = trial;
        self
    }

    /// The same, for a webview that reaches it over real HTTP, which follows redirects by itself.
    #[cfg_attr(not(feature = "dev"), allow(dead_code))]
    pub(crate) fn over_http(mut self) -> Self {
        self.over_http = true;
        self
    }

    pub(crate) fn origin(&self) -> &str {
        &self.origin
    }

    /// Keep `response`, the page at `path` a native screen's tap led to, for the webview's next
    /// load of it. Fetching the page again would lose what it showed once, such as a "Saved"
    /// message flashed by the form that redirected to it.
    pub(crate) fn keep(&self, path: &str, mut response: Response<Bytes>) {
        response.headers_mut().remove(LOCATION_HEADER);
        response.headers_mut().remove(REDIRECTED_HEADER);
        let kept = Kept { path: path.to_owned(), until: Instant::now() + KEPT_FOR, response };
        *self.kept.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(kept);
    }

    /// The kept page, when the webview loads `path` in time; it's given once.
    fn take_kept(&self, path: &str) -> Option<Response<Bytes>> {
        let mut kept = self.kept.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if kept.as_ref().is_some_and(|kept| Instant::now() > kept.until) {
            *kept = None;
        }
        kept.as_ref().is_some_and(|kept| kept.path == path).then(|| kept.take()).flatten().map(|kept| kept.response)
    }

    /// Send a request to the application and return its response.
    pub(crate) async fn handle(&self, request: Request<Bytes>) -> Response<Bytes> {
        let headers = request.headers();
        let inertia = headers.contains_key("x-inertia");
        let screen = headers.contains_key(laranative::view::SCREEN_REQUEST_HEADER);
        // WebKit doesn't follow a custom scheme's redirects for XHR, and Android can't return a
        // redirect from an intercepted request at all, so the bridge follows them for Inertia and
        // for native screens...
        let follow = ((inertia && !self.over_http) || screen).then(|| redirect_headers(headers));
        // ...and has a page the webview loads go where it redirects by itself, so the address is
        // the page's: an app opened from a notification starts on a redirect.
        let page = !inertia && !screen && accepts_html(headers);
        let client_redirects = page && !self.over_http;
        let mut path = request.uri().path_and_query().map_or_else(|| "/".to_owned(), |path| path.as_str().to_owned());

        if page
            && request.method() == http::Method::GET
            && let Some(kept) = self.take_kept(&path)
        {
            return kept;
        }

        let mut response = self.dispatch(request).await;
        if client_redirects && let Some(location) = self.redirect_target(&response) {
            return client_redirect(&location);
        }

        let mut redirected = false;
        if let Some(headers) = follow {
            for _ in 0..MAX_REDIRECTS {
                let Some(location) = self.redirect_target(&response) else {
                    break;
                };
                let mut next = Request::get(location.as_str()).body(Bytes::new()).unwrap_or_default();
                *next.headers_mut() = headers.clone();
                response = self.dispatch(next).await;
                path = location;
                redirected = true;
            }
        }
        if screen && redirected {
            response.headers_mut().insert(REDIRECTED_HEADER, HeaderValue::from_static("1"));
        }

        // An update's views that can't be rendered fail it, and a native screen shows it works. A
        // page is the webview's to say, once it's drawn (`update_shim.js`)...
        #[cfg(feature = "updates")]
        if let Some(trial) = self.trial.as_ref().filter(|_| screen || page) {
            if response.status().is_server_error() {
                trial.fails(&format!("{path} answered {}", response.status()));
            } else if screens::is_screen(&response) && response.status().is_success() {
                trial.works();
            }
        }

        if !screens::is_screen(&response) {
            if screen && let Ok(location) = HeaderValue::from_str(&path) {
                response.headers_mut().insert(LOCATION_HEADER, location);
            }
            return response;
        }

        if inertia {
            // A native screen isn't an Inertia page: Inertia loads it as a page instead...
            return screens::inertia_visit(&format!("{}{path}", self.origin));
        }
        let Ok(mut json) = serde_json::from_slice::<serde_json::Value>(response.body()) else {
            return response;
        };
        screens::inline_images(self, &mut json).await;
        // While developing, any screen loads again when it's pulled down, as a change is tried...
        if self.over_http
            && let Some(screen) = json.as_object_mut()
        {
            screen.insert("refreshable".to_owned(), serde_json::Value::Bool(true));
        }
        if page {
            // The plain rendering is for a browser: the dev server's (the dev console previews the
            // phone's webview), or a computer's, which has no native screens...
            let preview = self.over_http || !cfg!(any(target_os = "android", target_os = "ios"));
            return screens::host_page(&json, &path, preview);
        }

        let (mut parts, _) = response.into_parts();
        if let Ok(location) = HeaderValue::from_str(&path) {
            parts.headers.insert(LOCATION_HEADER, location);
        }
        parts.headers.remove(http::header::CONTENT_LENGTH);
        Response::from_parts(parts, Bytes::from(serde_json::to_vec(&json).unwrap_or_default()))
    }

    /// Send one request to the application, as it is, with the cookies.
    pub(crate) async fn dispatch(&self, request: Request<Bytes>) -> Response<Bytes> {
        let mut response = self.backend.handle(self.prepare(request)).await;
        self.cookies.store(response.headers().get_all(SET_COOKIE));
        response.headers_mut().remove(SET_COOKIE);
        response
    }

    /// Send one request to the application, as [`dispatch`](Browser::dispatch) does, and give its
    /// body as it comes: server-sent events, and other responses that stream.
    pub(crate) async fn stream(&self, request: Request<Bytes>) -> Response<crate::backend::BodyStream> {
        let mut response = self.backend.handle_streaming(self.prepare(request)).await;
        self.cookies.store(response.headers().get_all(SET_COOKIE));
        response.headers_mut().remove(SET_COOKIE);
        response
    }

    /// The request as the application should get it from its browser.
    fn prepare(&self, request: Request<Bytes>) -> Request<Bytes> {
        let (mut parts, body) = request.into_parts();

        // Webviews often leave out Sec-Fetch-Site for custom schemes, and browsers send it only
        // over HTTPS, and the CSRF check reads it. Keep an existing cross-site or same-site header
        // so a cross-site request without Origin/Referer is never upgraded to same-origin...
        if !self.is_same_origin(&parts.headers) {
            parts.headers.insert("sec-fetch-site", HeaderValue::from_static("cross-site"));
        } else if !parts.headers.get("sec-fetch-site").and_then(|value| value.to_str().ok()).is_some_and(|site| {
            let site = site.trim();
            site.eq_ignore_ascii_case("cross-site") || site.eq_ignore_ascii_case("same-site")
        }) {
            parts.headers.insert("sec-fetch-site", HeaderValue::from_static("same-origin"));
        }

        let path = parts.uri.path_and_query().map_or("/", |path| path.as_str());
        parts.uri = path.parse().unwrap_or_else(|_| Uri::from_static("/"));
        parts.headers.insert(HOST, self.host.clone());

        parts.headers.remove(COOKIE);
        if let Some(cookies) = self.cookies.header() {
            parts.headers.insert(COOKIE, cookies);
        }
        Request::from_parts(parts, body)
    }

    /// The path to fetch next when `response` redirects to a page of the application with
    /// `GET`, as `301`, `302`, and `303` do. Redirects elsewhere are the webview's to follow.
    pub(crate) fn redirect_target(&self, response: &Response<Bytes>) -> Option<String> {
        if !matches!(response.status().as_u16(), 301..=303) {
            return None;
        }

        let location = response.headers().get(http::header::LOCATION)?.to_str().ok()?;
        self.app_path(location)
    }

    /// `url`, one of the application's, as a path such as `/notes?page=2`; `None` for anywhere else.
    pub(crate) fn app_path(&self, url: &str) -> Option<String> {
        if url.starts_with('/') && !url.starts_with("//") && !url.contains('\\') {
            return Some(url.to_owned());
        }

        let path = url.strip_prefix(&self.origin)?;
        match path {
            "" => Some("/".to_owned()),
            path if path.starts_with(['/', '?']) && !path.starts_with("//") && !path.contains('\\') => {
                Some(path.to_owned())
            }
            _ => None,
        }
    }

    /// Whether a request came from the application's own pages.
    ///
    /// Only the app's webview can send requests to the bridge, and the shell keeps that webview on
    /// the app's origin. WebKit sends neither `Origin` nor `Referer` with an `XMLHttpRequest` to a
    /// custom scheme, so a request without either is the app's own. A request that names another
    /// origin, such as a page from another site, is not. In development, a page on the computer
    /// itself (`localhost`) is the app's too: it names the host it asked.
    fn is_same_origin(&self, headers: &http::HeaderMap) -> bool {
        let asked = headers.get(HOST).and_then(|host| host.to_str().ok()).map(|host| format!("http://{host}"));
        match headers.get(ORIGIN).or_else(|| headers.get(REFERER)) {
            Some(source) => source.to_str().is_ok_and(|source| {
                self.is_app_url(source) || asked.as_deref().is_some_and(|asked| is_on(source, asked))
            }),
            None => true,
        }
    }

    /// Whether `url` is on the application's origin, such as `http://laravel.localhost/notes`.
    pub(crate) fn is_app_url(&self, url: &str) -> bool {
        is_on(url, &self.origin)
    }
}

/// Whether `url` is on `origin`.
fn is_on(url: &str, origin: &str) -> bool {
    url == origin || url.strip_prefix(origin).is_some_and(|rest| rest.starts_with(['/', '?', '#']))
}

const MAX_REDIRECTS: usize = 5;

/// Whether a request takes HTML, as the webview's page loads do.
fn accepts_html(headers: &http::HeaderMap) -> bool {
    headers
        .get(http::header::ACCEPT)
        .and_then(|accept| accept.to_str().ok())
        .is_some_and(|accept| accept.contains("text/html"))
}

/// A page that sends the webview to `location`, the app's own path: what a redirect would do.
fn client_redirect(location: &str) -> Response<Bytes> {
    // A JavaScript string, which can't end the script early...
    let target = serde_json::to_string(location).unwrap_or_else(|_| "\"/\"".to_owned()).replace('<', "\\u003c");
    let html = format!("<!DOCTYPE html><meta charset=\"utf-8\"><script>location.replace({target})</script>");
    Response::builder()
        .status(http::StatusCode::OK)
        .header(http::header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(http::header::CACHE_CONTROL, "no-store")
        .body(Bytes::from(html))
        .unwrap_or_default()
}

/// The headers a followed redirect keeps: Inertia's, the native screens', and what the request
/// accepts. The body's headers belong to the original request alone.
fn redirect_headers(headers: &http::HeaderMap) -> http::HeaderMap {
    headers
        .iter()
        .filter(|(name, _)| {
            let name = name.as_str();
            name.starts_with("x-inertia")
                || name == laranative::view::SCREEN_REQUEST_HEADER
                || matches!(
                    name,
                    "accept" | "accept-language" | "x-requested-with" | "user-agent" | "origin" | "referer"
                )
        })
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{BoxFuture, ListenerError};

    struct NoopBackend;

    impl Backend for NoopBackend {
        fn handle(&self, _: Request<Bytes>) -> BoxFuture<'_, Response<Bytes>> {
            Box::pin(async { Response::new(Bytes::new()) })
        }

        fn dispatch_event(&self, _: String, _: serde_json::Value) -> BoxFuture<'_, Result<(), ListenerError>> {
            Box::pin(async { Ok(()) })
        }

        fn connect(&self, _: Arc<dyn laranative::Bridge>) {}
    }

    fn browser() -> Browser {
        Browser::new(
            Arc::new(NoopBackend),
            "http://laravel.localhost".to_owned(),
            HeaderValue::from_static("laravel.localhost"),
            CookieJar::default(),
        )
    }

    #[test]
    fn app_path_rejects_backslash_and_protocol_relative_urls() {
        let browser = browser();
        assert_eq!(browser.app_path("/notes?page=2").as_deref(), Some("/notes?page=2"));
        assert_eq!(browser.app_path("http://laravel.localhost/notes").as_deref(), Some("/notes"));
        assert_eq!(browser.app_path("//evil.example"), None);
        assert_eq!(browser.app_path("/\\evil.example"), None);
        assert_eq!(browser.app_path("/notes\\..\\x"), None);
        assert_eq!(browser.app_path("http://laravel.localhost/\\evil.example"), None);
    }

    #[test]
    fn prepare_preserves_cross_site_and_same_site_sec_fetch_site() {
        let browser = browser();

        let cross = Request::post("/notes").header("sec-fetch-site", "cross-site").body(Bytes::new()).unwrap();
        assert_eq!(browser.prepare(cross).headers()["sec-fetch-site"], "cross-site");

        let same_site = Request::post("/notes").header("sec-fetch-site", "same-site").body(Bytes::new()).unwrap();
        assert_eq!(browser.prepare(same_site).headers()["sec-fetch-site"], "same-site");

        // Foreign Origin still downgrades same-site to cross-site...
        let foreign = Request::post("/notes")
            .header("sec-fetch-site", "same-site")
            .header(ORIGIN, "https://evil.example")
            .body(Bytes::new())
            .unwrap();
        assert_eq!(browser.prepare(foreign).headers()["sec-fetch-site"], "cross-site");

        // Missing Sec-Fetch-Site on a same-origin/custom-scheme request becomes same-origin...
        let local = Request::post("/notes").body(Bytes::new()).unwrap();
        assert_eq!(browser.prepare(local).headers()["sec-fetch-site"], "same-origin");
    }
}
