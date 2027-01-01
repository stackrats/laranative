//! LaraNative's demo (`apps/demo`): a small Laravel app on a server of LaraNative's own, for whoever
//! has no app of theirs yet. The home screen opens it, and so does the code on laranative.com.

use std::sync::LazyLock;

use laranative_dev_protocol::ConnectLink;

/// The demo server, by the public half of its key, which it proves it has on each connection.
/// Whoever runs it keeps the other half: with a new one, the demo opens only in a LaraNative Dev
/// that has the new key here.
static SERVER: LazyLock<ConnectLink> = LazyLock::new(|| {
    ConnectLink::parse(
        "https://laranative.com/connect#url=https://demo.laranative.com:8443&token=none\
         &key=MCowBQYDK2VwAyEAJvMDJV-3o8Q-hsHx-O4SO99bxGuxvHXbCdZV3-dr8IM",
    )
    .expect("the demo's link is a connect link")
});

/// A link to a copy of the demo that nobody has had: each token gets its own.
pub fn link() -> ConnectLink {
    let mut link = SERVER.clone();
    link.token = laravel::str::random(32);
    link
}

/// Whether `link` leads to the demo server, and no other.
pub fn is(link: &ConnectLink) -> bool {
    link.is_same_server(&SERVER)
}

/// What the demo may ask the phone to do: nothing that reads what's the owner's. The home screen
/// says so, and this holds the demo to it.
const ALLOWED: &[&str] = &[
    "Biometrics.",
    "Browser.",
    "Device.GetInfo",
    "Device.Vibrate",
    "Dialog.",
    "Haptics.",
    "Notifications.",
    "Share.Url",
    "View.",
];

/// Whether the demo may call the native function `function`.
pub fn may_call(function: &str) -> bool {
    ALLOWED
        .iter()
        .any(|allowed| if allowed.ends_with('.') { function.starts_with(allowed) } else { function == *allowed })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_link_is_a_copy_of_its_own_on_the_demo_server() {
        let (first, second) = (link(), link());
        assert_eq!(first.address(), "demo.laranative.com:8443");
        assert!(first.is_secure() && first.token.len() == 32 && first.token != second.token);
        // ...as it reads back from a code, and through the phone's own end of the connection...
        let scanned = ConnectLink::parse(&first.web()).unwrap();
        assert!(is(&scanned));
        let mut relay = scanned.clone();
        relay.url = scanned.preview_url();
        assert!(is(&relay));
    }

    #[test]
    fn a_server_that_only_says_its_the_demo_isnt() {
        let named = ConnectLink::new(SERVER.url.clone(), "secret");
        assert!(!is(&named));
        assert!(!is(&named.with_server_key(b"another key")));
    }

    #[test]
    fn the_demo_reads_nothing_of_the_owners() {
        for fine in ["View.Show", "Haptics.Notification", "Biometrics.Prompt", "Notifications.Show", "Share.Url"] {
            assert!(may_call(fine), "{fine}");
        }
        for refused in [
            "Camera.GetPhoto",
            "Clipboard.ReadText",
            "Contacts.Pick",
            "File.Pick",
            "Geolocation.GetCurrentPosition",
            "Microphone.Start",
            "Photos.Save",
            "Scanner.Scan",
            "Share.File",
        ] {
            assert!(!may_call(refused), "{refused}");
        }
    }
}
