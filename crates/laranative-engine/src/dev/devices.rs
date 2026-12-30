//! The phones and emulators `adb` can see, the webviews in them that can be inspected, and what
//! those webviews print to their console.
//!
//! Debug builds of Android apps, LaraNative Dev and the app's own, let their webview be inspected
//! through a socket named `webview_devtools_remote_<pid>`. `adb forward` makes it a local port
//! speaking the Chrome DevTools protocol: the console's preview draws the screen from it and sends
//! taps back, Chrome's DevTools open on it, and this records the console of the app's own debug
//! builds, whether or not anyone is looking. (LaraNative Dev sends its page's console itself.)
//!
//! Each device also gets the dev server's port on its own loopback, through `adb reverse`, so a
//! phone plugged in by USB reaches the dev server when the Wi-Fi doesn't. LaraNative Dev falls
//! back to it by itself, and the console's Open in LaraNative Dev uses it.
//!
//! iPhones plugged in reach the dev server through Apple's USB service (see `iphones`). On a Mac
//! with Xcode, the iOS simulators booted there are listed too (see `simulators`).

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use laranative_dev_protocol::{ConnectLink, EntryKind};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_tungstenite::tungstenite::Message as WireMessage;

use super::feed::Feed;
use super::iphones::Iphones;
use super::simulators::Simulators;
use crate::toolchain::parse_devices;

/// LaraNative Dev's app ID.
pub(crate) const DEV_APP_ID: &str = "com.laranative.dev";
const POLL_EVERY: Duration = Duration::from_secs(2);
/// How long an `adb` command may take before it's given up on: a phone that's being unplugged
/// can hang it.
const ADB_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) struct Devices {
    adb: Option<PathBuf>,
    emulator: Option<PathBuf>,
    /// The apps whose webviews' consoles are recorded: LaraNative Dev and the app itself.
    packages: Vec<String>,
    /// The dev server's port on phones, through `adb reverse`, and the port on this computer it
    /// leads to.
    usb: Option<(u16, u16)>,
    /// The iPhones plugged in, which have it through Apple's USB service.
    iphones: Option<Iphones>,
    /// The iOS simulators, on a Mac with Xcode.
    simulators: Option<Simulators>,
    feed: Arc<Feed>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    devices: Vec<DeviceView>,
    /// The local ports forwarded to webviews: (serial, socket) → forward.
    forwards: HashMap<(String, String), Forward>,
    /// What the console calls each webview page, and where it is.
    targets: HashMap<String, Target>,
    keys: HashMap<(String, String, String), String>,
    next_key: u64,
    capturing: HashSet<String>,
    /// The console messages recorded lately, per target, so a reconnect's replay isn't recorded twice.
    seen: HashMap<String, VecDeque<u64>>,
    android: HashMap<String, Option<String>>,
    avd_names: HashMap<String, Option<String>>,
    avds: Option<(Instant, Vec<String>)>,
    pairing: Option<Pairing>,
    /// The devices given the dev server's port through `adb reverse`, and whether that worked.
    reversed: HashMap<String, bool>,
}

/// Pairing a phone for wireless debugging by QR code, as Android Studio does: the code holds a
/// name and password; the phone, scanning it from Developer options → Wireless debugging,
/// announces a pairing service by that name on the network; and `adb pair` answers it.
#[derive(Debug, Clone, Serialize)]
struct Pairing {
    name: String,
    /// `waiting`, `pairing`, `paired`, `failed` or `expired`.
    state: &'static str,
    message: String,
    qr: String,
}

struct Forward {
    port: u16,
    package: String,
}

struct Target {
    serial: String,
    port: u16,
    page: String,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct DeviceView {
    serial: String,
    model: String,
    emulator: bool,
    /// Connected over Wi-Fi (wireless debugging) rather than USB.
    wireless: bool,
    /// `device` when ready; `unauthorized` until the phone allows USB debugging.
    state: String,
    android: Option<String>,
    /// The emulator's AVD, such as `Pixel_8`.
    avd: Option<String>,
    /// Whether it reaches the dev server through adb, without the Wi-Fi.
    usb: bool,
    webviews: Vec<WebviewView>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct WebviewView {
    /// What the console calls it, for `/_laranative/cdp/<target>`.
    target: String,
    package: String,
    title: String,
    url: String,
    /// Chrome's DevTools for this webview's version, served by the console, to open with `?ws=`
    /// pointing at `/_laranative/cdp/<target>`.
    devtools: Option<String>,
    /// LaraNative Dev or the app itself, rather than another app's webview.
    ours: bool,
    /// Whether it's on the screen.
    visible: bool,
}

impl Devices {
    pub(crate) fn new(
        adb: Option<PathBuf>,
        emulator: Option<PathBuf>,
        app_id: Option<String>,
        feed: Arc<Feed>,
    ) -> Self {
        let packages = std::iter::once(DEV_APP_ID.to_owned()).chain(app_id).collect();
        Self {
            adb,
            emulator,
            packages,
            usb: None,
            iphones: None,
            simulators: None,
            feed,
            state: Mutex::new(State::default()),
        }
    }

    /// List the iOS simulators `simctl` sees too, and show their screens.
    pub(crate) fn with_simulators(mut self, simctl: Option<PathBuf>) -> Self {
        self.simulators = simctl.map(Simulators::new);
        self
    }

    /// Give each device the dev server's port `on_phone` on its loopback, leading to `here` on
    /// this computer.
    pub(crate) fn with_usb(mut self, on_phone: u16, here: u16) -> Self {
        self.usb = Some((on_phone, here));
        self.iphones = Some(Iphones::new(on_phone, here));
        self
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Look for devices and their webviews, iPhones, and booted simulators, every couple of
    /// seconds, for as long as `laranative dev` runs.
    pub(crate) async fn watch(self: Arc<Self>) {
        if self.adb.is_none() && self.iphones.is_none() && self.simulators.is_none() {
            return;
        }
        loop {
            if self.adb.is_some() {
                self.poll().await;
            }
            if let Some(iphones) = &self.iphones {
                iphones.poll().await;
            }
            self.poll_simulators().await;
            tokio::time::sleep(POLL_EVERY).await;
        }
    }

    pub(crate) async fn poll_simulators(&self) {
        if let Some(simulators) = &self.simulators {
            simulators.poll().await;
        }
    }

    async fn poll(self: &Arc<Self>) {
        let Some(listed) = self.adb(&["devices", "-l"]).await else { return };
        let mut views = Vec::new();

        for device in parse_devices(&listed) {
            let mut view = DeviceView {
                model: device.model.clone().unwrap_or_else(|| device.serial.clone()),
                wireless: device.serial.contains(':') || device.serial.contains("._adb-tls-connect."),
                emulator: device.emulator,
                state: device.state.clone(),
                serial: device.serial.clone(),
                android: None,
                avd: None,
                usb: false,
                webviews: Vec::new(),
            };
            if device.is_ready() {
                view.usb = self.reverse(&device.serial).await;
                view.android = self.android_version(&device.serial).await;
                if device.emulator {
                    view.avd = self.avd_name(&device.serial).await;
                    if let Some(avd) = &view.avd {
                        view.model = avd.replace('_', " ");
                    }
                }
                view.webviews = self.webviews(&device.serial, &view.model).await;
            }
            views.push(view);
        }

        let mut state = self.state();
        let serials: HashSet<&str> = views.iter().map(|view| view.serial.as_str()).collect();
        state.forwards.retain(|(serial, _), _| serials.contains(serial.as_str()));
        state.targets.retain(|_, target| serials.contains(target.serial.as_str()));
        state.reversed.retain(|serial, _| serials.contains(serial.as_str()));
        state.devices = views;
    }

    /// Give the device the dev server's port on its own loopback, once each time it connects.
    /// Whether it has it.
    async fn reverse(&self, serial: &str) -> bool {
        let Some((on_phone, here)) = self.usb else { return false };
        if let Some(reversed) = self.state().reversed.get(serial) {
            return *reversed;
        }
        let (on_phone, here) = (format!("tcp:{on_phone}"), format!("tcp:{here}"));
        // It fails when something on the phone has the port already: then the phone reaches the
        // dev server over Wi-Fi only, and the console shows it without USB...
        let reversed = self.adb_output(&["-s", serial, "reverse", &on_phone, &here], ADB_TIMEOUT).await;
        self.state().reversed.insert(serial.to_owned(), reversed.is_ok());
        reversed.is_ok()
    }

    async fn android_version(&self, serial: &str) -> Option<String> {
        if let Some(version) = self.state().android.get(serial) {
            return version.clone();
        }
        let version = self
            .adb(&["-s", serial, "shell", "getprop", "ro.build.version.release"])
            .await
            .map(|text| text.trim().to_owned());
        self.state().android.insert(serial.to_owned(), version.clone());
        version
    }

    async fn avd_name(&self, serial: &str) -> Option<String> {
        if let Some(name) = self.state().avd_names.get(serial) {
            return name.clone();
        }
        // `emu avd name` prints the name, then `OK`...
        let name = self
            .adb(&["-s", serial, "emu", "avd", "name"])
            .await
            .and_then(|text| text.lines().next().map(|line| line.trim().to_owned()));
        self.state().avd_names.insert(serial.to_owned(), name.clone());
        name
    }

    /// The device's inspectable webviews: forwarding new ones, forgetting closed ones, and
    /// recording the console of LaraNative's own.
    async fn webviews(self: &Arc<Self>, serial: &str, model: &str) -> Vec<WebviewView> {
        let sockets: BTreeSet<String> = self
            .adb(&["-s", serial, "shell", "grep -a devtools_remote /proc/net/unix"])
            .await
            .map(|text| parse_sockets(&text))
            .unwrap_or_default();

        // Closed apps' forwards go...
        let gone: Vec<((String, String), u16)> = self
            .state()
            .forwards
            .iter()
            .filter(|((device, socket), _)| device == serial && !sockets.contains(socket))
            .map(|(key, forward)| (key.clone(), forward.port))
            .collect();
        for (key, port) in gone {
            let _ = self.adb(&["-s", serial, "forward", "--remove", &format!("tcp:{port}")]).await;
            let mut state = self.state();
            state.forwards.remove(&key);
            state.targets.retain(|_, target| !(target.serial == serial && target.port == port));
        }

        // ...and new ones are forwarded to a free port here...
        for socket in &sockets {
            if self.state().forwards.contains_key(&(serial.to_owned(), socket.clone())) {
                continue;
            }
            let pid = socket.rsplit('_').next().unwrap_or_default();
            let package = self
                .adb(&["-s", serial, "shell", "cat", &format!("/proc/{pid}/cmdline")])
                .await
                .map(|text| {
                    text.trim_matches(|c: char| c == '\0' || c.is_whitespace())
                        .split('\0')
                        .next()
                        .unwrap_or_default()
                        .to_owned()
                })
                .unwrap_or_default();
            let Some(port) = self
                .adb(&["-s", serial, "forward", "tcp:0", &format!("localabstract:{socket}")])
                .await
                .and_then(|text| text.trim().parse::<u16>().ok())
            else {
                continue;
            };
            self.state().forwards.insert((serial.to_owned(), socket.clone()), Forward { port, package });
        }

        let forwards: Vec<(String, u16, String)> = self
            .state()
            .forwards
            .iter()
            .filter(|((device, _), _)| device == serial)
            .map(|((_, socket), forward)| (socket.clone(), forward.port, forward.package.clone()))
            .collect();

        let mut views = Vec::new();
        for (socket, port, package) in forwards {
            for page in pages(port).await {
                let ours = self.packages.contains(&package);
                let target = {
                    let mut state = self.state();
                    let key = (serial.to_owned(), socket.clone(), page.id.clone());
                    let target = if let Some(target) = state.keys.get(&key) {
                        target.clone()
                    } else {
                        state.next_key += 1;
                        let target = format!("t{}", state.next_key);
                        state.keys.insert(key, target.clone());
                        target
                    };
                    state
                        .targets
                        .insert(target.clone(), Target { serial: serial.to_owned(), port, page: page.id.clone() });
                    target
                };
                // LaraNative Dev sends its page's console itself, over the Wi-Fi; the app's own
                // debug builds can't, so their console comes from here...
                if ours && package != DEV_APP_ID && self.state().capturing.insert(target.clone()) {
                    tokio::spawn(Arc::clone(self).capture(target.clone(), model.to_owned()));
                }
                // A webview taken off the window, such as LaraNative Dev's connect screen, can't
                // be seen or previewed, though what it prints is still recorded...
                if !page.attached {
                    continue;
                }
                views.push(WebviewView {
                    target,
                    package: package.clone(),
                    title: page.title,
                    url: page.url,
                    devtools: page.devtools,
                    ours,
                    visible: page.visible,
                });
            }
        }
        views.sort_by_key(|view| (!view.ours, !view.visible));
        views
    }

    /// What the console's Devices panel shows.
    pub(crate) async fn snapshot(&self) -> Value {
        let avds = self.avds().await;
        let state = self.state();
        let running: HashSet<&str> = state.devices.iter().filter_map(|device| device.avd.as_deref()).collect();
        json!({
            "adb": self.adb.is_some(),
            "devices": state.devices,
            "emulators": avds.iter().map(|name| json!({ "name": name, "running": running.contains(name.as_str()) })).collect::<Vec<_>>(),
            "iphones": self.iphones.as_ref().map(Iphones::list).unwrap_or_default(),
            "xcode": self.simulators.is_some(),
            "simulators": self.simulators.as_ref().map(Simulators::list).unwrap_or_default(),
        })
    }

    /// `adb`, and whether the device `serial` is ready for it: to film its screen.
    pub(crate) fn ready(&self, serial: &str) -> Option<std::path::PathBuf> {
        let state = self.state();
        state
            .devices
            .iter()
            .any(|device| device.serial == serial && device.state == "device")
            .then(|| self.adb.clone())?
    }

    /// `simctl`, and whether the simulator `udid` is booted: to show its screen.
    pub(crate) fn simulator(&self, udid: &str) -> Option<PathBuf> {
        let simulators = self.simulators.as_ref()?;
        simulators.is_booted(udid).then(|| simulators.simctl().to_owned())
    }

    /// Whether the simulator `udid` was booted when last looked at.
    pub(crate) fn is_booted(&self, udid: &str) -> bool {
        self.simulators.as_ref().is_some_and(|simulators| simulators.is_booted(udid))
    }

    /// The webview's DevTools WebSocket, through its forwarded port.
    pub(crate) fn socket_url(&self, target: &str) -> Option<String> {
        let state = self.state();
        let target = state.targets.get(target)?;
        Some(format!("ws://127.0.0.1:{}/devtools/page/{}", target.port, target.page))
    }

    /// Do something on the device `serial`, for the console's buttons.
    pub(crate) async fn act(
        &self,
        serial: &str,
        action: &str,
        link: &ConnectLink,
        dev_app: Option<&Path>,
    ) -> Result<String, String> {
        if self.is_booted(serial) {
            return Err("The console shows a simulator's screen, and does nothing else on it: use the Simulator app."
                .to_owned());
        }
        let ready = self.state().devices.iter().any(|device| device.serial == serial && device.state == "device");
        if !ready {
            return Err("That device isn't connected, or hasn't allowed USB debugging yet.".to_owned());
        }

        match action {
            "connect" => self.open_link(serial, link).await,
            "install-dev-app" => {
                let apk = dev_app.ok_or(
                    "There's no LaraNative Dev APK to install: build it, or put one in ~/.laranative/dev-client.",
                )?;
                let installed = self
                    .adb_output(&["-s", serial, "install", "-r", &apk.to_string_lossy()], Duration::from_secs(300))
                    .await?;
                if !installed.contains("Success") {
                    return Err(format!("Installing failed: {}", installed.trim()));
                }
                self.open_link(serial, link)
                    .await
                    .map(|_| "Installed LaraNative Dev, and opened this app in it.".to_owned())
            }
            "back" => self.key(serial, "4").await,
            "home" => self.key(serial, "3").await,
            _ => Err(format!("`{action}` isn't something the console can do.")),
        }
    }

    /// Open LaraNative Dev on the device with this dev server's connect link: connecting without
    /// a QR code, and through adb when the device has the dev server's port, so it needs no Wi-Fi.
    async fn open_link(&self, serial: &str, link: &ConnectLink) -> Result<String, String> {
        let through_adb = self.reverse(serial).await;
        let link = if through_adb { link.over_usb() } else { link.clone() };
        // The device's shell reads the command, so the link is quoted: its `&` would end it...
        let quoted = format!("'{link}'");
        let output = self
            .adb_output(
                &["-s", serial, "shell", "am", "start", "-a", "android.intent.action.VIEW", "-d", &quoted, DEV_APP_ID],
                ADB_TIMEOUT,
            )
            .await?;
        if output.contains("Error") {
            return Err("LaraNative Dev isn't installed on it: install it first.".to_owned());
        }
        Ok(if through_adb {
            "Opened LaraNative Dev with this app, connected through adb.".to_owned()
        } else {
            "Opened LaraNative Dev with this app.".to_owned()
        })
    }

    async fn key(&self, serial: &str, code: &str) -> Result<String, String> {
        self.adb_output(&["-s", serial, "shell", "input", "keyevent", code], ADB_TIMEOUT).await.map(|_| String::new())
    }

    /// Start the emulator `name` in its own window. It shows up as a device once it has booted.
    pub(crate) async fn start_emulator(&self, name: &str) -> Result<String, String> {
        let emulator = self
            .emulator
            .as_ref()
            .ok_or("The Android emulator isn't installed: add it in Android Studio's SDK Manager.")?;
        if !self.avds().await.iter().any(|avd| avd == name) {
            return Err(format!("There's no emulator called {name}."));
        }

        let mut command = std::process::Command::new(emulator);
        command.args(["-avd", name]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        // Its own process group, so stopping `laranative dev` with Ctrl+C leaves it running...
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        command.spawn().map_err(|error| format!("The emulator didn't start: {error}"))?;
        Ok(format!("Starting {name}: it shows up here once it has booted."))
    }

    /// The emulators set up on this computer, looked up at most every half a minute.
    async fn avds(&self) -> Vec<String> {
        if let Some((when, avds)) = &self.state().avds
            && when.elapsed() < Duration::from_secs(30)
        {
            return avds.clone();
        }
        let Some(emulator) = &self.emulator else { return Vec::new() };
        let listed = run(emulator, &["-list-avds"], ADB_TIMEOUT).await.unwrap_or_default();
        // Newer emulators print notes such as `INFO | …` among the names...
        let avds: Vec<String> = listed
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.contains(' ') && !line.contains('|'))
            .map(str::to_owned)
            .collect();
        self.state().avds = Some((Instant::now(), avds.clone()));
        avds
    }

    /// Start pairing a phone for wireless debugging: the QR code to scan, which the phone answers
    /// for the next three minutes.
    pub(crate) fn start_pairing(self: &Arc<Self>) -> Result<Value, String> {
        if self.adb.is_none() {
            return Err("adb wasn't found: install Android SDK Platform-Tools.".to_owned());
        }
        let name = format!("laranative-{}", random_text(6)?);
        let password = random_text(10)?;
        let qr = super::host::qr_svg(&format!("WIFI:T:ADB;S:{name};P:{password};;"))
            .ok_or("The pairing code couldn't be drawn.")?;
        let pairing = Pairing { name: name.clone(), state: "waiting", message: String::new(), qr };
        self.state().pairing = Some(pairing.clone());
        tokio::spawn(Arc::clone(self).pair(name, password));
        Ok(serde_json::to_value(pairing).unwrap_or_default())
    }

    /// How the latest pairing is going.
    pub(crate) fn pairing(&self) -> Value {
        serde_json::to_value(&self.state().pairing).unwrap_or_default()
    }

    fn set_pairing(&self, name: &str, state: &'static str, message: impl Into<String>) {
        if let Some(pairing) = self.state().pairing.as_mut().filter(|pairing| pairing.name == name) {
            pairing.state = state;
            pairing.message = message.into();
        }
    }

    /// Wait for the phone that scanned the code `name`, pair with it, and connect to it.
    async fn pair(self: Arc<Self>, name: String, password: String) {
        let deadline = Instant::now() + Duration::from_secs(180);
        loop {
            if self.state().pairing.as_ref().is_none_or(|pairing| pairing.name != name) {
                return;
            }
            if Instant::now() > deadline {
                return self.set_pairing(&name, "expired", "No phone scanned the code in time: start again.");
            }
            let services = self.adb(&["mdns", "services"]).await.map(|text| parse_mdns(&text)).unwrap_or_default();
            if let Some(address) = services
                .iter()
                .find(|service| service.0 == name && service.1.starts_with("_adb-tls-pairing"))
                .map(|service| service.2.clone())
            {
                break self.finish_pairing(&name, &address, &password).await;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }

    async fn finish_pairing(&self, name: &str, address: &str, password: &str) {
        self.set_pairing(name, "pairing", format!("Pairing with the phone at {address}…"));
        let paired = match self.adb_output(&["pair", address, password], Duration::from_secs(30)).await {
            Ok(text) if text.contains("Successfully paired") => text,
            Ok(text) | Err(text) => {
                return self.set_pairing(name, "failed", format!("Pairing failed: {}", text.trim()));
            }
        };

        // Then connect to it: the phone announces a connect service under its own name...
        let guid = paired.split("[guid=").nth(1).and_then(|rest| rest.split(']').next()).unwrap_or_default().to_owned();
        for _ in 0..15 {
            let services = self.adb(&["mdns", "services"]).await.map(|text| parse_mdns(&text)).unwrap_or_default();
            if let Some(connect) = services
                .iter()
                .find(|service| service.1.starts_with("_adb-tls-connect") && (guid.is_empty() || service.0 == guid))
            {
                let _ = self.adb(&["connect", &connect.2]).await;
                return self.set_pairing(name, "paired", "Paired: the phone shows under Devices, and connects again by itself while Wireless debugging is on.");
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        self.set_pairing(
            name,
            "paired",
            "Paired. If the phone doesn't show under Devices, turn Wireless debugging off and on again.",
        );
    }

    /// Remove the ports forwarded to webviews, and the dev server's port from devices, when
    /// `laranative dev` stops.
    pub(crate) async fn forget_forwards(&self) {
        let forwards: Vec<(String, u16)> =
            self.state().forwards.drain().map(|((serial, _), forward)| (serial, forward.port)).collect();
        for (serial, port) in forwards {
            let _ = self.adb(&["-s", &serial, "forward", "--remove", &format!("tcp:{port}")]).await;
        }
        let reversed: Vec<String> =
            self.state().reversed.drain().filter_map(|(serial, reversed)| reversed.then_some(serial)).collect();
        if let Some((on_phone, _)) = self.usb {
            for serial in reversed {
                let _ = self.adb(&["-s", &serial, "reverse", "--remove", &format!("tcp:{on_phone}")]).await;
            }
        }
    }

    /// Record what the webview `target` prints to its console, until it closes.
    async fn capture(self: Arc<Self>, target: String, device: String) {
        if let Some(url) = self.socket_url(&target)
            && let Ok((socket, _)) = tokio_tungstenite::connect_async(url.as_str()).await
        {
            let (mut sink, mut stream) = socket.split();
            let mut enabled = true;
            for (id, method) in [(1, "Runtime.enable"), (2, "Log.enable")] {
                let request = json!({ "id": id, "method": method }).to_string();
                enabled &= sink.send(WireMessage::text(request)).await.is_ok();
            }
            while enabled && let Some(Ok(message)) = stream.next().await {
                let WireMessage::Text(text) = message else { continue };
                let Ok(message) = serde_json::from_str::<Value>(text.as_str()) else { continue };
                if let Some((stamp, kind)) = console_entry(&message, &device)
                    && self.is_new(&target, stamp, &kind)
                {
                    self.feed.record_console(kind);
                }
            }
        }
        self.state().capturing.remove(&target);
    }

    /// Whether a console message hasn't been recorded already: reconnecting replays the ones
    /// the webview kept.
    fn is_new(&self, target: &str, stamp: f64, kind: &EntryKind) -> bool {
        let mut hasher = DefaultHasher::new();
        stamp.to_bits().hash(&mut hasher);
        if let EntryKind::Console { message, .. } = kind {
            message.hash(&mut hasher);
        }
        let id = hasher.finish();

        let mut state = self.state();
        let seen = state.seen.entry(target.to_owned()).or_default();
        if seen.contains(&id) {
            return false;
        }
        if seen.len() == 500 {
            seen.pop_front();
        }
        seen.push_back(id);
        true
    }

    async fn adb(&self, args: &[&str]) -> Option<String> {
        run(self.adb.as_ref()?, args, ADB_TIMEOUT).await
    }

    /// Run `adb`, and say what went wrong when it fails.
    async fn adb_output(&self, args: &[&str], timeout: Duration) -> Result<String, String> {
        let adb = self.adb.as_ref().ok_or("adb wasn't found: install Android SDK Platform-Tools.")?;
        let output = tokio::time::timeout(
            timeout,
            tokio::process::Command::new(adb).args(args).stdin(Stdio::null()).kill_on_drop(true).output(),
        )
        .await
        .map_err(|_| "adb took too long: is the device still connected?".to_owned())?
        .map_err(|error| format!("adb didn't run: {error}"))?;
        let text = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        if output.status.success() { Ok(text) } else { Err(text.trim().to_owned()) }
    }
}

/// Run `program` and return what it printed, if it succeeded in time.
async fn run(program: &Path, args: &[&str], timeout: Duration) -> Option<String> {
    let command = tokio::process::Command::new(program).args(args).stdin(Stdio::null()).kill_on_drop(true).output();
    let output = tokio::time::timeout(timeout, command).await.ok()?.ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `(instance, service, address)` for each service in what `adb mdns services` printed.
fn parse_mdns(text: &str) -> Vec<(String, String, String)> {
    text.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let (instance, service, address) = (words.next()?, words.next()?, words.next()?);
            service.starts_with("_adb").then(|| (instance.to_owned(), service.to_owned(), address.to_owned()))
        })
        .collect()
}

/// Random letters and digits, for a pairing code's name and password.
fn random_text(length: usize) -> Result<String, String> {
    const CHARACTERS: &[u8] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let mut bytes = vec![0u8; length];
    getrandom::fill(&mut bytes).map_err(|error| format!("couldn't generate a pairing code: {error}"))?;
    Ok(bytes.iter().map(|byte| CHARACTERS[usize::from(*byte) % CHARACTERS.len()] as char).collect())
}

/// The webview DevTools sockets in a device's `/proc/net/unix`.
fn parse_sockets(text: &str) -> BTreeSet<String> {
    text.lines()
        .filter_map(|line| line.split_whitespace().last()?.strip_prefix('@'))
        .filter(|name| name.strip_prefix("webview_devtools_remote_").is_some_and(|pid| pid.parse::<u32>().is_ok()))
        .map(str::to_owned)
        .collect()
}

struct Page {
    id: String,
    title: String,
    url: String,
    devtools: Option<String>,
    visible: bool,
    attached: bool,
}

/// The pages a webview's DevTools lists at `/json/list`.
async fn pages(port: u16) -> Vec<Page> {
    let fetch = async {
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.ok()?;
        // DevTools answers HTTP/1.1 only, for localhost or an IP address...
        stream.write_all(b"GET /json/list HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").await.ok()?;
        let mut response = Vec::new();
        let mut buffer = [0u8; 8192];
        loop {
            let read = stream.read(&mut buffer).await.ok()?;
            response.extend_from_slice(&buffer[..read]);
            if read == 0 || body_of(&response).is_some() {
                break;
            }
        }
        body_of(&response).map(str::to_owned).or_else(|| Some(String::from_utf8_lossy(&response).into_owned()))
    };
    let Ok(Some(response)) = tokio::time::timeout(Duration::from_secs(2), fetch).await else { return Vec::new() };
    let body = response.split_once("\r\n\r\n").map_or(response.as_str(), |(_, body)| body);
    parse_pages(body)
}

/// A response's body, once all of it has arrived by its `Content-Length`.
fn body_of(response: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(response).ok()?;
    let (head, body) = text.split_once("\r\n\r\n")?;
    let length: usize = head.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim().eq_ignore_ascii_case("content-length").then(|| value.trim().parse().ok())?
    })?;
    (body.len() >= length).then_some(body)
}

fn parse_pages(body: &str) -> Vec<Page> {
    let Ok(Value::Array(pages)) = serde_json::from_str::<Value>(body) else { return Vec::new() };
    pages
        .iter()
        .filter(|page| page["type"] == "page")
        .filter_map(|page| {
            let text = |name: &str| page[name].as_str().unwrap_or_default().to_owned();
            let description: Value =
                serde_json::from_str(page["description"].as_str().unwrap_or("{}")).unwrap_or_default();
            let devtools = page["devtoolsFrontendUrl"]
                .as_str()
                .and_then(|url| super::devtools::local_url(url.split('?').next().unwrap_or(url)));
            Some(Page {
                id: page["id"].as_str()?.to_owned(),
                title: text("title"),
                url: text("url"),
                devtools,
                visible: description["visible"].as_bool().unwrap_or(true),
                attached: description["attached"].as_bool().unwrap_or(true),
            })
        })
        .collect()
}

/// A console entry from a DevTools message, with the webview's timestamp for it.
fn console_entry(message: &Value, device: &str) -> Option<(f64, EntryKind)> {
    let params = &message["params"];
    let console = |level: &str, message: String, source: Option<String>, stack: Option<String>| EntryKind::Console {
        level: level.to_owned(),
        message,
        source,
        stack,
        device: device.to_owned(),
    };

    match message["method"].as_str()? {
        "Runtime.consoleAPICalled" => {
            let level = match params["type"].as_str()? {
                "error" | "assert" => "error",
                "warning" => "warn",
                "info" => "info",
                "debug" | "trace" => "debug",
                "endGroup" | "clear" => return None,
                _ => "log",
            };
            let arguments = params["args"].as_array().map(Vec::as_slice).unwrap_or_default();
            let frame = &params["stackTrace"]["callFrames"][0];
            Some((
                params["timestamp"].as_f64().unwrap_or_default(),
                console(level, format_arguments(arguments), source(frame), None),
            ))
        }
        "Runtime.exceptionThrown" => {
            let details = &params["exceptionDetails"];
            let description = details["exception"]["description"]
                .as_str()
                .or_else(|| details["text"].as_str())
                .unwrap_or("Uncaught error");
            let (first, stack) = description
                .split_once('\n')
                .map_or((description, None), |(first, rest)| (first, Some(rest.to_owned())));
            let message = if first.starts_with("Uncaught") { first.to_owned() } else { format!("Uncaught {first}") };
            Some((params["timestamp"].as_f64().unwrap_or_default(), console("error", message, source(details), stack)))
        }
        "Log.entryAdded" => {
            let entry = &params["entry"];
            let level = match entry["level"].as_str()? {
                "error" => "error",
                "warning" => "warn",
                _ => return None,
            };
            Some((
                entry["timestamp"].as_f64().unwrap_or_default(),
                console(level, entry["text"].as_str()?.to_owned(), source(entry), None),
            ))
        }
        _ => None,
    }
}

/// `url:line` from a DevTools call frame or message, with lines counted from 1.
fn source(at: &Value) -> Option<String> {
    let url = at["url"].as_str().filter(|url| !url.is_empty())?;
    Some(match at["lineNumber"].as_u64() {
        Some(line) => format!("{url}:{}", line + 1),
        None => url.to_owned(),
    })
}

/// `console.log`'s arguments as the browser's console would show them, `%s` and all.
fn format_arguments(arguments: &[Value]) -> String {
    let mut rest = arguments.iter();
    let mut text = String::new();

    if let Some(first) = arguments.first()
        && first["type"] == "string"
        && let Some(format) = first["value"].as_str()
    {
        rest.next();
        let mut chars = format.chars().peekable();
        while let Some(c) = chars.next() {
            match (c, chars.peek()) {
                ('%', Some('s' | 'd' | 'i' | 'f' | 'o' | 'O' | 'c')) => {
                    let directive = chars.next();
                    let argument = rest.next();
                    if directive != Some('c')
                        && let Some(argument) = argument
                    {
                        text.push_str(&describe(argument));
                    }
                }
                ('%', Some('%')) => {
                    chars.next();
                    text.push('%');
                }
                _ => text.push(c),
            }
        }
    }

    for argument in rest {
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&describe(argument));
    }
    text
}

/// A DevTools `RemoteObject` as text: strings as they are, objects from their preview.
fn describe(value: &Value) -> String {
    match value["type"].as_str().unwrap_or_default() {
        "string" => value["value"].as_str().unwrap_or_default().to_owned(),
        "undefined" => "undefined".to_owned(),
        "object" if value["subtype"] == "null" => "null".to_owned(),
        "object" if value["subtype"] != "error" && value["preview"].is_object() => preview(&value["preview"]),
        _ => value["unserializableValue"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| value["description"].as_str().map(str::to_owned))
            .or_else(|| (!value["value"].is_null()).then(|| value["value"].to_string()))
            .unwrap_or_default(),
    }
}

fn preview(preview: &Value) -> String {
    let properties = preview["properties"].as_array().map(Vec::as_slice).unwrap_or_default();
    let array = preview["subtype"] == "array";
    let mut parts: Vec<String> = properties
        .iter()
        .map(|property| {
            let value = property["value"].as_str().unwrap_or_default();
            let value = if property["type"] == "string" { format!("{value:?}") } else { value.to_owned() };
            if array { value } else { format!("{}: {value}", property["name"].as_str().unwrap_or_default()) }
        })
        .collect();
    if preview["overflow"] == true {
        parts.push("…".to_owned());
    }
    if array { format!("[{}]", parts.join(", ")) } else { format!("{{{}}}", parts.join(", ")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webview_sockets_are_found_among_the_devices_sockets() {
        let text = "0000000000000000: 00000002 00000000 00010000 0001 01 54321 @webview_devtools_remote_1726\n\
                    0000000000000000: 00000002 00000000 00010000 0001 01 54322 @chrome_devtools_remote\n\
                    0000000000000000: 00000002 00000000 00010000 0001 01 54323 @webview_devtools_remote_x\n";
        assert_eq!(
            parse_sockets(text).into_iter().collect::<Vec<_>>(),
            vec!["webview_devtools_remote_1726".to_owned()]
        );
    }

    #[test]
    fn phones_offering_pairing_are_found_on_the_network() {
        let text = "List of discovered mdns services\nadb-2B061FDH-xYz\t_adb-tls-connect._tcp\t192.0.2.40:37211\nlaranative-abc123\t_adb-tls-pairing._tcp\t192.0.2.40:41235\n";
        let services = parse_mdns(text);
        assert_eq!(services.len(), 2);
        assert_eq!(
            services[1],
            ("laranative-abc123".to_owned(), "_adb-tls-pairing._tcp".to_owned(), "192.0.2.40:41235".to_owned())
        );
        assert_eq!(random_text(10).unwrap().len(), 10);
    }

    #[test]
    fn pages_come_with_the_devtools_that_match_the_webview() {
        let body = r#"[{"description":"{\"attached\":true,\"visible\":false}","devtoolsFrontendUrl":"https://chrome-devtools-frontend.appspot.com/serve_rev/@49ec/inspector.html?ws=localhost:9333/devtools/page/F8","id":"F8","title":"Notes","type":"page","url":"http://laravel.localhost/"},{"id":"W1","type":"service_worker","title":"","url":""}]"#;
        let pages = parse_pages(body);
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].id, "F8");
        assert_eq!(pages[0].devtools.as_deref(), Some("/_laranative/devtools/@49ec/inspector.html"));
        assert!(!pages[0].visible);
    }

    #[test]
    fn a_response_is_complete_once_its_length_has_arrived() {
        assert_eq!(body_of(b"HTTP/1.1 200 OK\r\nContent-Length:4\r\n\r\n[{}]"), Some("[{}]"));
        assert_eq!(body_of(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n[{}]"), None);
        assert_eq!(body_of(b"HTTP/1.1 200 OK\r\nContent-Le"), None);
    }

    #[test]
    fn console_calls_read_as_the_browser_shows_them() {
        let message = json!({
            "method": "Runtime.consoleAPICalled",
            "params": {
                "type": "warning",
                "timestamp": 1_700_000_000_000.5,
                "args": [
                    { "type": "string", "value": "saved %s in %dms" },
                    { "type": "string", "value": "note" },
                    { "type": "number", "value": 12, "description": "12" },
                    { "type": "object", "preview": { "type": "object", "overflow": false, "properties": [
                        { "name": "id", "type": "number", "value": "3" },
                        { "name": "body", "type": "string", "value": "Hi" }
                    ] } },
                    { "type": "object", "subtype": "array", "preview": { "subtype": "array", "overflow": true, "properties": [
                        { "name": "0", "type": "number", "value": "1" }
                    ] } }
                ],
                "stackTrace": { "callFrames": [{ "url": "http://preview.test:8000/build/app.js", "lineNumber": 41 }] }
            }
        });
        let (_, kind) = console_entry(&message, "Pixel 8").unwrap();
        assert_eq!(
            kind,
            EntryKind::Console {
                level: "warn".into(),
                message: r#"saved note in 12ms {id: 3, body: "Hi"} [1, …]"#.into(),
                source: Some("http://preview.test:8000/build/app.js:42".into()),
                stack: None,
                device: "Pixel 8".into(),
            }
        );
    }

    #[test]
    fn uncaught_errors_keep_their_stack() {
        let message = json!({
            "method": "Runtime.exceptionThrown",
            "params": { "timestamp": 1.0, "exceptionDetails": {
                "text": "Uncaught", "url": "http://x/app.js", "lineNumber": 0,
                "exception": { "description": "TypeError: notes.map is not a function\n    at Notes (app.js:1:200)" }
            } }
        });
        let (_, kind) = console_entry(&message, "Pixel 8").unwrap();
        let EntryKind::Console { level, message, stack, source, .. } = kind else { panic!() };
        assert_eq!(level, "error");
        assert_eq!(message, "Uncaught TypeError: notes.map is not a function");
        assert_eq!(stack.as_deref(), Some("    at Notes (app.js:1:200)"));
        assert_eq!(source.as_deref(), Some("http://x/app.js:1"));
    }

    #[test]
    fn only_warnings_and_errors_come_from_the_browsers_own_log() {
        let entry = |level: &str| json!({ "method": "Log.entryAdded", "params": { "entry": { "level": level, "text": "Failed to load resource", "timestamp": 1.0 } } });
        assert!(console_entry(&entry("error"), "x").is_some());
        assert!(console_entry(&entry("verbose"), "x").is_none());
    }
}
