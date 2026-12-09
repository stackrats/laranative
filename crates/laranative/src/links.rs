//! Links that open the app: a link to the app's website opens the app instead of the browser,
//! at the same path, once the website says the app may. Android calls them App Links and iOS
//! Universal Links.
//!
//! `laranative links add https://example.com` sets the app up for the domain. The website then
//! serves two files, which name the app and are read by the phone when the app is installed:
//!
//! - `/.well-known/assetlinks.json`, for Android: the app's package and the SHA-256 fingerprints
//!   of the certificates it's signed with;
//! - `/.well-known/apple-app-site-association`, for iOS: the app's team and bundle ID.
//!
//! When the website is the same Laravel Rust app, deployed, [`routes`] serves both from its
//! `.env`, once the app has LaraNative's [service provider](crate::ServiceProvider):
//!
//! ```text
//! LARANATIVE_ANDROID_PACKAGE=com.example.app
//! # Play's app signing key (Play Console → Test and release → App integrity), and the key of
//! # builds you install yourself, comma-separated
//! LARANATIVE_ANDROID_CERT_SHA256=AB:CD:…,12:34:…
//! # The team ID and bundle ID, comma-separated for several apps
//! LARANATIVE_IOS_APP_ID=ABCDE12345.com.example.app
//! # The paths that open the iOS apps, comma-separated: every one, unless it says
//! LARANATIVE_IOS_PATHS=/join/*
//! ```
//!
//! A file whose settings aren't there is a 404, so a server without them claims no app.

use serde_json::{Value, json};

/// The apps a website lets open its links.
#[derive(Debug, Clone, PartialEq, Eq)]
// The section's derive brings a `Default` of its own, from the environment...
#[cfg_attr(feature = "laravel-rust", derive(laravel::config::Section))]
#[cfg_attr(not(feature = "laravel-rust"), derive(Default))]
pub struct Associations {
    /// The Android app's package name, such as `com.example.app`.
    #[cfg_attr(feature = "laravel-rust", env("LARANATIVE_ANDROID_PACKAGE"))]
    pub android_package: Option<String>,
    /// The SHA-256 fingerprints of the certificates the Android app is signed with,
    /// comma-separated, as `keytool -list -v` prints them.
    #[cfg_attr(feature = "laravel-rust", env("LARANATIVE_ANDROID_CERT_SHA256"))]
    pub android_fingerprints: Option<String>,
    /// The iOS apps, as `<team ID>.<bundle ID>`, comma-separated.
    #[cfg_attr(feature = "laravel-rust", env("LARANATIVE_IOS_APP_ID"))]
    pub ios_app_ids: Option<String>,
    /// The paths whose links open the iOS apps, comma-separated, such as `/join/*`: every path,
    /// unless it says. (Android's are in the app, in its `deep-link` settings.)
    #[cfg_attr(feature = "laravel-rust", env("LARANATIVE_IOS_PATHS"))]
    pub ios_paths: Option<String>,
}

impl Associations {
    /// `assetlinks.json`, if the Android app and its fingerprints are set.
    pub fn asset_links(&self) -> Option<Value> {
        let package = self.android_package.as_deref().map(str::trim).filter(|package| !package.is_empty())?;
        let fingerprints = list(self.android_fingerprints.as_deref())
            .into_iter()
            .map(|fingerprint| fingerprint.to_ascii_uppercase())
            .collect::<Vec<_>>();
        if fingerprints.is_empty() {
            return None;
        }
        Some(json!([{
            "relation": ["delegate_permission/common.handle_all_urls"],
            "target": {
                "namespace": "android_app",
                "package_name": package,
                "sha256_cert_fingerprints": fingerprints,
            },
        }]))
    }

    /// `apple-app-site-association`, if the iOS apps are set: the paths given open them, or every
    /// path.
    pub fn apple_app_site_association(&self) -> Option<Value> {
        let apps = list(self.ios_app_ids.as_deref());
        if apps.is_empty() {
            return None;
        }
        let mut paths = list(self.ios_paths.as_deref());
        if paths.is_empty() {
            paths.push("/*".to_owned());
        }
        let components: Vec<Value> = paths.into_iter().map(|path| json!({ "/": path })).collect();
        Some(json!({
            "applinks": {
                "details": [{
                    "appIDs": apps,
                    "components": components,
                }],
            },
        }))
    }
}

fn list(text: Option<&str>) -> Vec<String> {
    text.unwrap_or_default().split(',').map(str::trim).filter(|item| !item.is_empty()).map(str::to_owned).collect()
}

/// Serve `/.well-known/assetlinks.json` and `/.well-known/apple-app-site-association` from the
/// app's [`Associations`], in the app's routes:
///
/// ```ignore
/// pub fn routes(route: &mut Router) {
///     laranative::links::routes(route);
///     // …
/// }
/// ```
#[cfg(feature = "laravel-rust")]
pub fn routes(route: &mut laravel::routing::Router) {
    route.get("/.well-known/assetlinks.json", async || {
        respond(laravel::config().get::<Associations>().and_then(Associations::asset_links))
    });
    route.get("/.well-known/apple-app-site-association", async || {
        respond(laravel::config().get::<Associations>().and_then(Associations::apple_app_site_association))
    });
}

#[cfg(feature = "laravel-rust")]
fn respond(file: Option<Value>) -> laravel::http::Response {
    use laravel::http::{IntoResponse as _, header};

    match file {
        // Phones read it straight from here: JSON, with no redirect...
        Some(file) => laravel::http::Json(file).with_headers([(header::CONTENT_TYPE, "application/json")]),
        None => laravel::abort(404).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_needs_the_package_and_a_fingerprint() {
        let mut associations = Associations {
            android_package: Some("com.example.app".into()),
            android_fingerprints: Some(" ab:cd , 12:34,".into()),
            ios_app_ids: None,
            ios_paths: None,
        };
        assert_eq!(
            associations.asset_links().unwrap(),
            json!([{
                "relation": ["delegate_permission/common.handle_all_urls"],
                "target": {
                    "namespace": "android_app",
                    "package_name": "com.example.app",
                    "sha256_cert_fingerprints": ["AB:CD", "12:34"],
                },
            }])
        );
        associations.android_fingerprints = Some(" ".into());
        assert_eq!(associations.asset_links(), None);
        assert_eq!(Associations::default().asset_links(), None);
    }

    #[test]
    fn ios_opens_every_path_for_each_app() {
        let associations =
            Associations { ios_app_ids: Some("ABCDE12345.com.example.app".into()), ..Associations::default() };
        assert_eq!(
            associations.apple_app_site_association().unwrap(),
            json!({ "applinks": { "details": [{
                "appIDs": ["ABCDE12345.com.example.app"],
                "components": [{ "/": "/*" }],
            }] } })
        );
        assert_eq!(Associations::default().apple_app_site_association(), None);
    }

    #[test]
    fn ios_opens_only_the_paths_given() {
        let associations = Associations {
            ios_app_ids: Some("ABCDE12345.com.laranative.dev".into()),
            ios_paths: Some(" /connect , /connect/* ,".into()),
            ..Associations::default()
        };
        assert_eq!(
            associations.apple_app_site_association().unwrap()["applinks"]["details"][0]["components"],
            json!([{ "/": "/connect" }, { "/": "/connect/*" }])
        );
    }
}
