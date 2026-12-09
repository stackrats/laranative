use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use cookie::Cookie;
use cookie::time::OffsetDateTime;
use http::HeaderValue;
use http::header::GetAll;

/// The cookies the application set, kept by the bridge instead of the webview.
///
/// Webviews don't store cookies from custom-scheme responses reliably, so the bridge acts as the
/// browser: it stores each `Set-Cookie` and sends the cookies back with every request. There is
/// one origin, so cookies are keyed by name alone.
///
/// A persistent jar keeps them in a file too, so a session (a login) outlives the app being
/// closed or stopped by the system, as it would in a browser that's reopened.
#[derive(Debug, Default)]
pub(crate) struct CookieJar {
    cookies: Mutex<BTreeMap<String, Cookie<'static>>>,
    file: Option<PathBuf>,
}

impl CookieJar {
    /// A jar kept in `file`, with the cookies already there that haven't expired.
    pub(crate) fn persistent(file: PathBuf) -> Self {
        let cookies = std::fs::read_to_string(&file)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| Cookie::parse(line.to_owned()).ok())
            .filter(|cookie| !is_expired(cookie))
            .map(|cookie| (cookie.name().to_owned(), cookie))
            .collect();
        Self { cookies: Mutex::new(cookies), file: Some(file) }
    }

    pub(crate) fn store(&self, headers: GetAll<'_, HeaderValue>) {
        let mut cookies = self.cookies.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut changed = false;

        for header in headers {
            let Some(mut cookie) = header.to_str().ok().and_then(|value| Cookie::parse(value.to_owned()).ok()) else {
                continue;
            };

            changed = true;
            if is_expired(&cookie) {
                cookies.remove(cookie.name());
            } else {
                // `Max-Age` counts from now: kept as a date, it still means the same tomorrow...
                if let Some(age) = cookie.max_age() {
                    cookie.set_expires(OffsetDateTime::now_utc() + age);
                    cookie.set_max_age(None);
                }
                cookies.insert(cookie.name().to_owned(), cookie);
            }
        }

        if changed && let Some(file) = &self.file {
            let lines: String = cookies.values().map(|cookie| format!("{cookie}\n")).collect();
            if let Err(error) = write_atomically(file, &lines) {
                tracing::warn!(%error, "the app's cookies couldn't be saved, so its session ends when it closes");
            }
        }
    }

    pub(crate) fn header(&self) -> Option<HeaderValue> {
        let mut cookies = self.cookies.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        cookies.retain(|_, cookie| !is_expired(cookie));
        if cookies.is_empty() {
            return None;
        }

        let header = cookies
            .values()
            .map(|cookie| format!("{}={}", cookie.name(), cookie.value()))
            .collect::<Vec<_>>()
            .join("; ");

        HeaderValue::from_str(&header).ok()
    }
}

/// Write `file` whole or not at all: a half-written jar would lose the session.
fn write_atomically(file: &std::path::Path, contents: &str) -> std::io::Result<()> {
    let partial = file.with_extension("partial");
    std::fs::write(&partial, contents)?;
    std::fs::rename(&partial, file)
}

fn is_expired(cookie: &Cookie<'_>) -> bool {
    if cookie.max_age().is_some_and(|age| age.is_zero() || age.is_negative()) {
        return true;
    }

    cookie.expires_datetime().is_some_and(|expires| expires <= OffsetDateTime::now_utc())
}

#[cfg(test)]
mod tests {
    use http::HeaderMap;
    use http::header::SET_COOKIE;

    use super::*;

    #[test]
    fn keeps_cookies_until_they_expire() {
        let jar = CookieJar::default();
        let mut headers = HeaderMap::new();
        headers.append(SET_COOKIE, HeaderValue::from_static("session=abc; Path=/; HttpOnly"));
        headers.append(SET_COOKIE, HeaderValue::from_static("XSRF-TOKEN=xyz%3D; Path=/"));
        jar.store(headers.get_all(SET_COOKIE));

        assert_eq!(jar.header().unwrap(), "XSRF-TOKEN=xyz%3D; session=abc");

        let mut headers = HeaderMap::new();
        headers.append(SET_COOKIE, HeaderValue::from_static("session=; Max-Age=0; Path=/"));
        jar.store(headers.get_all(SET_COOKIE));

        assert_eq!(jar.header().unwrap(), "XSRF-TOKEN=xyz%3D");
    }

    #[test]
    fn a_persistent_jar_outlives_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("cookies");
        let jar = CookieJar::persistent(file.clone());
        let mut headers = HeaderMap::new();
        headers
            .append(SET_COOKIE, HeaderValue::from_static("laravel_session=eyJpdiI6; Max-Age=7200; Path=/; HttpOnly"));
        headers.append(SET_COOKIE, HeaderValue::from_static("gone=x; Max-Age=0"));
        jar.store(headers.get_all(SET_COOKIE));
        drop(jar);

        // The app starts again, and the session is still there, expiring when it would have...
        let jar = CookieJar::persistent(file.clone());
        assert_eq!(jar.header().unwrap(), "laravel_session=eyJpdiI6");
        let saved = std::fs::read_to_string(&file).unwrap();
        assert!(saved.contains("Expires=") && !saved.contains("Max-Age"), "{saved}");
    }
}
