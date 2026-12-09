//! Links that open the app: a link to its website (an App Link on Android, a Universal Link on
//! iOS) or in its own URL scheme opens the app at that link's path, as a link on the web would
//! open the page. Only ever a visit: a link can't send a form.

use url::Url;

/// Where in the app `link` opens it: an `https` link's path and query, such as
/// `https://example.com/waypoints/3?tab=photos` at `/waypoints/3?tab=photos`; a link in the app's
/// own scheme with its host as the path's start, such as `waypoint://waypoints/3` at
/// `/waypoints/3`.
pub fn path(link: &Url) -> Option<String> {
    let path = match link.scheme() {
        "https" | "http" => link.path().to_owned(),
        _ => format!("/{}/{}", link.host_str().unwrap_or_default(), link.path()),
    };
    // One slash to start, so the path can't be taken for another host (`//example.com`)...
    let mut path = format!("/{}", path.trim_start_matches('/'));
    while path.contains("//") {
        path = path.replace("//", "/");
    }
    // `waypoint://about` is `/about`, not `/about/`...
    if path.len() > 1 && path.ends_with('/') && !link.path().ends_with('/') {
        path.pop();
    }
    if let Some(query) = link.query().filter(|query| !query.is_empty()) {
        path.push('?');
        path.push_str(query);
    }
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(link: &str) -> String {
        path(&Url::parse(link).unwrap()).unwrap()
    }

    #[test]
    fn website_links_open_at_their_path() {
        assert_eq!(at("https://example.com"), "/");
        assert_eq!(at("https://example.com/waypoints/3?tab=photos#top"), "/waypoints/3?tab=photos");
        assert_eq!(at("https://example.com//evil.example/x"), "/evil.example/x");
    }

    #[test]
    fn the_apps_own_scheme_starts_at_its_host() {
        assert_eq!(at("waypoint://waypoints/3"), "/waypoints/3");
        assert_eq!(at("waypoint:///waypoints/3?x=1"), "/waypoints/3?x=1");
        assert_eq!(at("waypoint://"), "/");
        assert_eq!(at("waypoint://about"), "/about");
        assert_eq!(at("waypoint://about/"), "/about/");
        assert_eq!(at("waypoint:waypoints/3"), "/waypoints/3");
        assert_eq!(at("waypoint://auth/callback?code=abc"), "/auth/callback?code=abc");
    }
}
