//! What the console asks of the dev server that serves it: `laranative dev`, which implements
//! [`DevServer`], or [`Sample`](crate::sample::Sample) in the console's own tests.

use futures_util::future::BoxFuture;
use futures_util::stream::BoxStream;
use laranative_dev_protocol::{Entry, ServerState};
use serde::Serialize;
use serde_json::Value;

/// The dev server the console is part of. The console asks; the dev server knows: the app it's
/// running, the phones that connect to it, and the devices `adb` sees.
pub trait DevServer: Send + Sync + 'static {
    /// The app, its connect link and the phone using it, for the console's header and panel.
    fn overview(&self) -> Overview;

    /// Everything the dev server has kept, oldest first.
    fn entries(&self) -> Vec<Entry>;

    /// Each entry as it's recorded, from now on.
    fn follow(&self) -> BoxStream<'static, Entry>;

    /// The phones and emulators `adb` sees, their inspectable webviews, and the emulators set up
    /// on this computer, as the Devices panel shows them, with the iPhones plugged in; on a Mac
    /// with Xcode, the iOS simulators booted there too, whose screens the console shows, view only.
    fn devices(&self) -> BoxFuture<'_, Value>;

    /// Do `action` on the device `serial`: `connect` (open the app in LaraNative Dev),
    /// `install-dev-app`, `back` or `home`. What happened, for people, or why it didn't.
    fn act(&self, serial: String, action: String) -> BoxFuture<'_, Result<String, String>>;

    /// Start the emulator `name`, in its own window.
    fn start_emulator(&self, name: String) -> BoxFuture<'_, Result<String, String>>;

    /// Start pairing a phone for wireless debugging, by the QR code [`pairing`](Self::pairing)
    /// then shows.
    fn start_pairing(&self) -> Result<(), String>;

    /// How the latest pairing is going, with its QR code: `null` when there's none.
    fn pairing(&self) -> Value;
}

/// The app the dev server runs and how to reach it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Overview {
    /// The app's address on the network, as `http://192.168.1.20:8000`.
    pub app: String,
    /// The link LaraNative Dev connects with, which the QR code holds.
    pub link: String,
    /// The connect link's QR code, as SVG.
    pub qr: String,
    /// The phone connected now, if any.
    pub phone: Option<String>,
    /// Whether it has opened the app.
    pub phone_ready: bool,
    pub server: Server,
    /// Where phones download LaraNative Dev, when this dev server has an APK to offer.
    pub dev_app: Option<DevApp>,
}

/// What the app is doing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Server {
    pub state: ServerState,
    /// Why it's building, or the compiler's errors when it didn't build.
    pub message: Option<String>,
}

/// LaraNative Dev's APK, for phones that haven't got it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DevApp {
    pub url: String,
    /// The download's QR code, as SVG.
    pub qr: String,
}
