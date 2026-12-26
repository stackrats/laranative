//! The conformance suite: what LaraNative's app API does, as data every language's API is held to.
//!
//! `conformance/` at the repository's root has, for each case, the native calls an API function
//! makes (with the phone's answers it's given), what it returns, the JSON a native screen is, and
//! what event helpers and links make of their input. This test is the reference: Rust's API
//! writes the files (`LARANATIVE_BLESS=1 cargo test -p laranative --test conformance`) and is
//! checked against them. LaraNative for Go's tests read the same files, and so will any other
//! language's, so the APIs can't drift apart, and a new language has its checklist.
//!
//! Numbers are compared as JSON numbers, so cases use values `f32` keeps exactly.

use std::collections::BTreeMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use laranative::view::{self, Screen};
use laranative::{Error, NativeEvent};
use serde_json::{Value, json};

/// What the phone answers in a case, by function: a result, or `{"error": {code, message}}`.
#[derive(Default)]
struct Phone {
    answers: BTreeMap<String, Value>,
    calls: Vec<Value>,
}

#[derive(Clone, Default)]
struct Recorder(Arc<Mutex<Phone>>);

impl laranative::Bridge for Recorder {
    fn call(&self, function: &str, parameters: Value) -> laranative::Call {
        let mut phone = self.0.lock().unwrap();
        phone.calls.push(json!({ "function": function, "parameters": parameters }));
        let answer = phone.answers.get(function).cloned().unwrap_or_else(|| json!({}));
        let function = function.to_owned();
        Box::pin(async move {
            // A failure is `{"error": {code, message}}`: some answers have an `error` string of
            // their own, which their function reads...
            match answer.get("error").filter(|error| error.is_object()) {
                Some(error) => Err(Error::Native {
                    function,
                    code: error["code"].as_str().unwrap_or_default().to_owned(),
                    message: error["message"].as_str().unwrap_or_default().to_owned(),
                }),
                None => Ok(answer),
            }
        })
    }
}

type Run = Box<dyn Fn() -> Pin<Box<dyn Future<Output = Value>>>>;

/// A case: its name, the phone's answers, and what to run.
fn case(name: &'static str, answers: Value, run: Run) -> (&'static str, Value, Run) {
    (name, answers, run)
}

macro_rules! run {
    ($body:expr) => {
        Box::new(|| Box::pin(async move { $body }))
    };
}

/// A unit result or an error, as the files keep it.
fn unit(result: Result<(), Error>) -> Value {
    result.map_or_else(|error| failure(&error), |()| Value::Null)
}

fn value<T>(result: Result<T, Error>, to_json: impl FnOnce(T) -> Value) -> Value {
    result.map_or_else(|error| failure(&error), to_json)
}

/// An error as the files keep it: its kind, and for a native failure its code and message, which
/// are the API's own words. An unexpected result's details are the JSON decoder's, which differ
/// from language to language, so they're left out.
fn failure(error: &Error) -> Value {
    match error {
        Error::Unavailable => json!({ "error": { "kind": "unavailable" } }),
        Error::Native { function, code, message } => {
            json!({ "error": { "kind": "native", "function": function, "code": code, "message": message } })
        }
        Error::UnexpectedResult { function, .. } => {
            json!({ "error": { "kind": "unexpected", "function": function } })
        }
    }
}

fn denied(code: &str, message: &str) -> Value {
    json!({ "error": { "code": code, "message": message } })
}

fn granted() -> Value {
    json!({ "location": "granted", "coarseLocation": "granted" })
}

fn position(position: laranative::geolocation::Position) -> Value {
    json!({
        "latitude": position.latitude,
        "longitude": position.longitude,
        "accuracy": position.accuracy,
        "altitude": position.altitude,
        "speed": position.speed,
        "heading": position.heading,
        "timestamp": position.timestamp,
    })
}

fn location() -> Value {
    json!({ "timestamp": 1_767_225_600_000_u64, "coords": {
        "latitude": -36.875, "longitude": 174.75, "accuracy": 12.5, "altitude": 30.25, "speed": null, "heading": 90.0
    } })
}

#[allow(clippy::too_many_lines)]
fn calls() -> Vec<(&'static str, Value, Run)> {
    use laranative::*;

    vec![
        case("audio.play", json!({}), run!(unit(audio::play("/storage/notes/hello.m4a").await))),
        case("audio.stop", json!({}), run!(unit(audio::stop().await))),
        case("background.when_online", json!({}), run!(unit(background::when_online().await))),
        case(
            "biometrics.status",
            json!({ "Biometrics.Status": { "isAvailable": true, "biometryType": 2 } }),
            run!(value(biometrics::status().await, |status| json!({
                "is_available": status.is_available, "biometry_type": status.biometry_type, "error": status.error
            }))),
        ),
        case(
            "biometrics.prompt",
            json!({}),
            run!(value(
                biometrics::prompt("Open the vault")
                    .title("Vault")
                    .subtitle("Your sealed notes")
                    .cancel_title("Not now")
                    .allow_device_credential(false)
                    .authenticate()
                    .await,
                |passed| json!(passed)
            )),
        ),
        case(
            "biometrics.prompt.refused",
            json!({ "Biometrics.Prompt": denied("userCancel", "Cancelled") }),
            run!(value(biometrics::prompt("Open the vault").authenticate().await, |passed| json!(passed))),
        ),
        case(
            "biometrics.prompt.failed",
            json!({ "Biometrics.Prompt": denied("notEnrolled", "No fingerprints") }),
            run!(value(biometrics::prompt("Open the vault").authenticate().await, |passed| json!(passed))),
        ),
        case("browser.open", json!({}), run!(unit(browser::open("https://laranative.com").await))),
        case("browser.open_in_app", json!({}), run!(unit(browser::open_in_app("https://laranative.com/docs").await))),
        case("browser.open_auth", json!({}), run!(unit(browser::open_auth("https://example.com/oauth").await))),
        case("camera.take_photo", json!({}), run!(unit(camera::take_photo("photo-1").await))),
        case("camera.record_video", json!({}), run!(unit(camera::record_video("video-1", Some(30)).await))),
        case("camera.record_video.unlimited", json!({}), run!(unit(camera::record_video("video-2", None).await))),
        case("camera.pick", json!({}), run!(unit(camera::pick("pick-1", camera::Kind::Images, 5).await))),
        case("camera.pick.one_video", json!({}), run!(unit(camera::pick("pick-2", camera::Kind::Videos, 1).await))),
        case("camera.pick.all", json!({}), run!(unit(camera::pick("pick-3", camera::Kind::All, 3).await))),
        case("clipboard.write", json!({}), run!(unit(clipboard::write("hello").await))),
        case(
            "clipboard.read",
            json!({ "Clipboard.ReadText": { "text": "hi there" } }),
            run!(value(clipboard::read().await, |text| json!(text))),
        ),
        case(
            "clipboard.read.empty",
            json!({ "Clipboard.ReadText": { "text": "" } }),
            run!(value(clipboard::read().await, |text| json!(text))),
        ),
        case(
            "device.info",
            json!({ "Device.GetInfo": { "info": "{\"name\":\"Pixel 9\",\"model\":\"sdk_gphone64\",\"platform\":\"android\",\"operatingSystem\":\"android\",\"osVersion\":\"16\",\"manufacturer\":\"Google\",\"isVirtual\":true,\"webViewVersion\":\"140.0\"}" } }),
            run!(value(device::info().await, |info| json!({
                "name": info.name, "model": info.model, "platform": info.platform,
                "operating_system": info.operating_system, "os_version": info.os_version,
                "manufacturer": info.manufacturer, "is_virtual": info.is_virtual,
                "web_view_version": info.web_view_version,
            }))),
        ),
        case(
            "device.info.error",
            json!({ "Device.GetInfo": { "info": "{\"error\":\"no context\"}" } }),
            run!(value(device::info().await, |_| Value::Null)),
        ),
        case(
            "device.battery",
            json!({ "Device.GetBatteryInfo": { "info": { "batteryLevel": 0.75, "isCharging": true } } }),
            run!(value(device::battery().await, |battery| json!({
                "battery_level": battery.battery_level, "is_charging": battery.is_charging
            }))),
        ),
        case(
            "device.battery.unknown_level",
            json!({ "Device.GetBatteryInfo": { "info": { "batteryLevel": -1.0, "isCharging": false } } }),
            run!(value(device::battery().await, |battery| json!({
                "battery_level": battery.battery_level, "is_charging": battery.is_charging
            }))),
        ),
        case("device.vibrate", json!({}), run!(unit(device::vibrate().await))),
        case("device.flashlight", json!({}), run!(unit(device::flashlight(true).await))),
        case(
            "device.flashlight.none",
            json!({ "Device.Flashlight": denied("UNAVAILABLE", "This device has no flashlight") }),
            run!(unit(device::flashlight(false).await)),
        ),
        case("dialog.toast", json!({}), run!(unit(dialog::toast("Note saved").await))),
        case(
            "dialog.alert",
            json!({}),
            run!(unit(
                dialog::alert("Delete the note?", "It can't be undone.")
                    .button("Cancel")
                    .button("Delete")
                    .id("delete-7")
                    .show()
                    .await
            )),
        ),
        case("dialog.alert.plain", json!({}), run!(unit(dialog::alert("Saved", "Your note is safe.").show().await))),
        case("file.open", json!({}), run!(unit(file::open("/data/invoice.pdf").await))),
        case(
            "file.open.unavailable",
            json!({ "File.Open": denied("UNAVAILABLE", "Nothing on this phone opens it") }),
            run!(unit(file::open("/data/drawing.dwg").await)),
        ),
        case("file.move", json!({}), run!(unit(file::move_file("/tmp/a.jpg", "/data/b.jpg").await))),
        case("file.copy", json!({}), run!(unit(file::copy("/tmp/a.jpg", "/data/b.jpg").await))),
        case(
            "file.copy.failed",
            json!({ "File.Copy": { "success": false, "error": "no space left" } }),
            run!(unit(file::copy("/tmp/a.jpg", "/data/b.jpg").await)),
        ),
        case(
            "geolocation.current_position",
            json!({ "Geolocation.CheckPermissions": granted(), "Geolocation.GetCurrentPosition": location() }),
            run!(value(geolocation::current_position().await, position)),
        ),
        case(
            "geolocation.current_position.asks",
            json!({
                "Geolocation.CheckPermissions": { "location": "prompt" },
                "Geolocation.RequestPermissions": { "location": "denied", "coarseLocation": "granted" },
                "Geolocation.GetCurrentPosition": location(),
            }),
            run!(value(geolocation::current_position().await, position)),
        ),
        case(
            "geolocation.current_position.denied",
            json!({
                "Geolocation.CheckPermissions": { "location": "denied" },
                "Geolocation.RequestPermissions": { "location": "denied" },
            }),
            run!(value(geolocation::current_position().await, position)),
        ),
        case(
            "geolocation.position",
            json!({ "Geolocation.GetCurrentPosition": location() }),
            run!(value(geolocation::position(false).await, position)),
        ),
        case(
            "geolocation.recent_position",
            json!({ "Geolocation.GetCurrentPosition": location() }),
            run!(value(geolocation::recent_position(Duration::from_secs(60)).await, position)),
        ),
        case(
            "geolocation.permissions",
            json!({ "Geolocation.CheckPermissions": { "location": "prompt", "coarseLocation": "granted" } }),
            run!(value(geolocation::permissions().await, |permissions| json!({
                "location": permissions.location, "coarse_location": permissions.coarse_location,
                "is_granted": permissions.is_granted(),
            }))),
        ),
        case(
            "geolocation.request_permissions",
            json!({ "Geolocation.RequestPermissions": { "location": "denied" } }),
            run!(value(geolocation::request_permissions().await, |permissions| json!({
                "location": permissions.location, "coarse_location": permissions.coarse_location,
                "is_granted": permissions.is_granted(),
            }))),
        ),
        case(
            "geolocation.watch",
            json!({ "Geolocation.CheckPermissions": granted() }),
            run!(unit(geolocation::watch().start().await)),
        ),
        case(
            "geolocation.watch.options",
            json!({
                "Geolocation.CheckPermissions": { "location": "prompt" },
                "Geolocation.RequestPermissions": granted(),
            }),
            run!(unit(
                geolocation::watch().distance(25.5).interval(Duration::from_secs(5)).high_accuracy(false).start().await
            )),
        ),
        case(
            "geolocation.watch.denied",
            json!({
                "Geolocation.CheckPermissions": { "location": "denied" },
                "Geolocation.RequestPermissions": { "location": "denied" },
            }),
            run!(unit(geolocation::watch().start().await)),
        ),
        case("geolocation.stop_watching", json!({}), run!(unit(geolocation::stop_watching().await))),
        case("haptics.impact", json!({}), run!(unit(haptics::impact(haptics::Impact::Heavy).await))),
        case("haptics.impact.soft", json!({}), run!(unit(haptics::impact(haptics::Impact::Soft).await))),
        case("haptics.feedback", json!({}), run!(unit(haptics::feedback(haptics::Feedback::Warning).await))),
        case("haptics.selection", json!({}), run!(unit(haptics::selection().await))),
        case("haptics.vibrate", json!({}), run!(unit(haptics::vibrate(200).await))),
        case("microphone.start", json!({}), run!(unit(microphone::start("memo-1", Some(60)).await))),
        case("microphone.start.unlimited", json!({}), run!(unit(microphone::start("memo-2", None).await))),
        case("microphone.stop", json!({}), run!(unit(microphone::stop().await))),
        case("microphone.pause", json!({}), run!(unit(microphone::pause().await))),
        case("microphone.resume", json!({}), run!(unit(microphone::resume().await))),
        case(
            "microphone.status",
            json!({ "Microphone.GetStatus": { "status": "recording" } }),
            run!(value(microphone::status().await, |status| json!(status))),
        ),
        case("microphone.status.unknown", json!({}), run!(value(microphone::status().await, |status| json!(status)))),
        case(
            "microphone.level",
            json!({ "Microphone.GetLevel": { "level": 0.5 } }),
            run!(value(microphone::level().await, |level| json!(level))),
        ),
        case(
            "network.status",
            json!({ "Network.Status": { "connected": true, "type": "cellular", "isExpensive": true } }),
            run!(value(network::status().await, |status| json!({
                "connected": status.connected, "kind": status.kind,
                "is_expensive": status.is_expensive, "is_constrained": status.is_constrained,
            }))),
        ),
        case(
            "network.status.empty",
            json!({}),
            run!(value(network::status().await, |status| json!({
                "connected": status.connected, "kind": status.kind,
                "is_expensive": status.is_expensive, "is_constrained": status.is_constrained,
            }))),
        ),
        case(
            "notifications.register_for_push",
            json!({ "Notifications.RegisterForPush": { "deviceToken": "token-1" } }),
            run!(value(laranative::push::register().await, |token| json!(token))),
        ),
        case(
            "notifications.register_for_push.no_token",
            json!({}),
            run!(value(laranative::push::register().await, |token| json!(token))),
        ),
        case(
            "notifications.can_push",
            json!({ "Notifications.PushConfigured": { "configured": true } }),
            run!(value(laranative::push::is_configured().await, |configured| json!(configured))),
        ),
        case("notifications.unregister_for_push", json!({}), run!(unit(laranative::push::unregister().await))),
        case(
            "notifications.show",
            json!({ "Notifications.CheckPermissions": { "permissionState": "granted" } }),
            run!(unit(
                notifications::notification(7, "Water the plants")
                    .body("The ferns are thirsty")
                    .at(UNIX_EPOCH + Duration::from_millis(1_893_456_000_250))
                    .extra(json!({ "url": "/plants" }))
                    .show()
                    .await
            )),
        ),
        case(
            "notifications.show.now",
            json!({ "Notifications.CheckPermissions": { "permissionState": "granted" } }),
            run!(unit(notifications::notification(8, "Saved").show().await)),
        ),
        case(
            "notifications.show.asks",
            json!({
                "Notifications.CheckPermissions": { "permissionState": "prompt" },
                "Notifications.RequestPermissions": { "permissionState": "granted" },
            }),
            run!(unit(notifications::notification(9, "Hello").show().await)),
        ),
        case(
            "notifications.show.denied",
            json!({
                "Notifications.CheckPermissions": { "permissionState": "denied" },
                "Notifications.RequestPermissions": { "permissionState": "denied" },
            }),
            run!(unit(notifications::notification(10, "Hello").show().await)),
        ),
        case(
            "notifications.show.daily",
            json!({ "Notifications.CheckPermissions": { "permissionState": "granted" } }),
            run!(unit(notifications::notification(11, "Write a few lines").daily(20, 30).show().await)),
        ),
        case(
            "notifications.show.weekly",
            json!({ "Notifications.CheckPermissions": { "permissionState": "granted" } }),
            run!(unit(
                notifications::notification(12, "Put the bins out")
                    .weekly(notifications::Weekday::Sunday, 19, 0)
                    .show()
                    .await
            )),
        ),
        case("notifications.cancel", json!({}), run!(unit(notifications::cancel(&[1, 2]).await))),
        case(
            "notifications.pending",
            json!({ "Notifications.Pending": [{ "id": 7 }, { "id": 8 }] }),
            run!(value(notifications::pending().await, |pending| json!(pending))),
        ),
        case(
            "notifications.is_permitted",
            json!({ "Notifications.CheckPermissions": { "permissionState": "granted" } }),
            run!(value(notifications::is_permitted().await, |permitted| json!(permitted))),
        ),
        case(
            "notifications.request_permission",
            json!({ "Notifications.RequestPermissions": { "permissionState": "denied" } }),
            run!(value(notifications::request_permission().await, |permitted| json!(permitted))),
        ),
        case(
            "scanner.scan",
            json!({
                "Scanner.CheckPermissions": { "camera": "granted" },
                "Scanner.Scan": { "content": "https://laranative.com", "format": "QR_CODE" },
            }),
            run!(value(scanner::scan().await, |code| code.map_or(Value::Null, |code| json!({
                "content": code.content, "format": code.format
            })))),
        ),
        case(
            "scanner.scan.asks",
            json!({
                "Scanner.CheckPermissions": { "camera": "prompt" },
                "Scanner.RequestPermissions": { "camera": "granted" },
                "Scanner.Scan": { "content": "4006381333931", "format": "EAN_13" },
            }),
            run!(value(scanner::scan().await, |code| code.map_or(Value::Null, |code| json!({
                "content": code.content, "format": code.format
            })))),
        ),
        case(
            "scanner.scan.denied",
            json!({ "Scanner.CheckPermissions": { "camera": "denied" }, "Scanner.RequestPermissions": { "camera": "denied" } }),
            run!(value(scanner::scan().await, |code| code.map_or(Value::Null, |code| json!({
                "content": code.content, "format": code.format
            })))),
        ),
        case(
            "scanner.scan.cancelled",
            json!({ "Scanner.CheckPermissions": { "camera": "granted" }, "Scanner.Scan": denied("SCAN", "Scan cancelled") }),
            run!(value(scanner::scan().await, |code| code.map_or(Value::Null, |code| json!({
                "content": code.content, "format": code.format
            })))),
        ),
        case("scanner.cancel", json!({}), run!(unit(scanner::cancel().await))),
        case("secure_storage.set", json!({}), run!(unit(secure_storage::set("vault-key", "s3cret").await))),
        case(
            "secure_storage.get",
            json!({ "SecureStorage.Get": { "value": "s3cret" } }),
            run!(value(secure_storage::get("vault-key").await, |stored| json!(stored))),
        ),
        case(
            "secure_storage.get.missing",
            json!({ "SecureStorage.Get": { "value": null } }),
            run!(value(secure_storage::get("vault-key").await, |stored| json!(stored))),
        ),
        case("secure_storage.delete", json!({}), run!(unit(secure_storage::delete("vault-key").await))),
        case(
            "share.url",
            json!({}),
            run!(unit(share::url("Waypoint", "The lookout", "https://laranative.com/w/1").await)),
        ),
        case("share.url.text", json!({}), run!(unit(share::url("Waypoint", "The lookout", "").await))),
        case(
            "share.url.failed",
            json!({ "Share.Url": { "error": "nothing to share" } }),
            run!(unit(share::url("", "", "").await)),
        ),
        case("share.file", json!({}), run!(unit(share::file("Photo", "From the lookout", "/data/p.jpg").await))),
        case(
            "share.file.failed",
            json!({ "Share.File": { "error": "no app can share it" } }),
            run!(unit(share::file("Photo", "From the lookout", "/data/p.jpg").await)),
        ),
        case("system.open_app_settings", json!({}), run!(unit(system::open_app_settings().await))),
        case("system.keep_awake", json!({}), run!(unit(system::keep_awake(true).await))),
        case(
            "system.lock_orientation",
            json!({}),
            run!(unit(system::lock_orientation(system::Orientation::Portrait).await)),
        ),
        case("system.privacy_screen", json!({}), run!(unit(system::privacy_screen(true).await))),
        case(
            "file.pick",
            json!({ "File.Pick": { "files": [
                { "path": "/data/cache/plan.pdf", "name": "plan.pdf", "mime_type": "application/pdf", "size": 1200 }
            ] } }),
            run!(value(file::picker().types(["application/pdf"]).multiple().pick().await, |files| {
                json!(files
                .iter()
                .map(|file| json!({ "path": file.path, "name": file.name, "mime_type": file.mime_type, "size": file.size }))
                .collect::<Vec<_>>())
            })),
        ),
        case("file.pick.none", json!({}), run!(value(file::picker().pick().await, |files| json!(files.len())))),
        case(
            "contacts.phone_number",
            json!({ "Contacts.Pick": { "contact": { "name": "Ada", "value": "+64 21 555 0100" } } }),
            run!(value(contacts::phone_number().await, |picked| json!(
                picked.map(|picked| json!({ "name": picked.name, "value": picked.value }))
            ))),
        ),
        case(
            "contacts.email.none",
            json!({ "Contacts.Pick": { "contact": null } }),
            run!(value(contacts::email().await, |picked| json!(picked.map(|picked| picked.value)))),
        ),
        case(
            "calendar.add",
            json!({ "Calendar.Add": { "outcome": "saved" } }),
            run!(value(
                calendar::event("The finale")
                    .starts(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_765_000_000))
                    .location("The park")
                    .notes("Bring water")
                    .add()
                    .await,
                |outcome| json!(outcome.as_str())
            )),
        ),
        case(
            "calendar.add.all_day",
            json!({ "Calendar.Add": { "outcome": "opened" } }),
            run!(value(
                calendar::event("Quest day")
                    .starts(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_765_000_000))
                    .ends(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_765_086_400))
                    .all_day()
                    .add()
                    .await,
                |outcome| json!(outcome.as_str())
            )),
        ),
        case(
            "calendar.add.cancelled",
            json!({ "Calendar.Add": { "outcome": "cancelled" } }),
            run!(value(
                calendar::event("Quest day")
                    .starts(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_765_000_000))
                    .add()
                    .await,
                |outcome| json!(outcome.as_str())
            )),
        ),
        // An answer that doesn't say what became of it isn't taken as saved.
        case(
            "calendar.add.no_outcome",
            json!({ "Calendar.Add": { "added": true } }),
            run!(value(
                calendar::event("Quest day")
                    .starts(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_765_000_000))
                    .add()
                    .await,
                |outcome| json!(outcome.as_str())
            )),
        ),
        case("notifications.set_badge", json!({}), run!(unit(notifications::set_badge(3).await))),
        case("review.request", json!({}), run!(unit(review::request().await))),
        case("photos.save", json!({}), run!(unit(photos::save("/data/files/photo.jpg").await))),
        case(
            "purchases.products",
            json!({ "Purchases.Products": { "products": [
                { "id": "premium", "title": "Premium", "description": "Every quest", "price": "$4.99" }
            ] } }),
            run!(value(purchases::products(["premium", "coins"]).await, |products| {
                json!(products
                .iter()
                .map(|product| json!({ "id": product.id, "title": product.title, "description": product.description, "price": product.price }))
                .collect::<Vec<_>>())
            })),
        ),
        case(
            "purchases.buy",
            json!({ "Purchases.Buy": { "purchase": { "product": "premium", "id": "GPA.1", "token": "t0k3n", "state": "purchased" } } }),
            run!(value(purchases::buy("premium").await, |bought| {
                json!(bought.map(|purchase| json!({
                "product": purchase.product, "id": purchase.id, "token": purchase.token, "purchased": purchase.is_purchased()
            })))
            })),
        ),
        case(
            "purchases.buy.cancelled",
            json!({ "Purchases.Buy": { "purchase": null } }),
            run!(value(purchases::buy("premium").await, |bought| json!(bought.is_some()))),
        ),
        case(
            "purchases.finish",
            json!({ "Purchases.Buy": { "purchase": { "product": "coins", "id": "GPA.2", "token": "c0ins", "state": "purchased" } } }),
            run!(unit(match purchases::buy("coins").await {
                Ok(Some(bought)) => purchases::finish(&bought, true).await,
                Ok(None) => Ok(()),
                Err(error) => Err(error),
            })),
        ),
        case(
            "purchases.owned",
            json!({ "Purchases.Owned": { "purchases": [
                { "product": "premium", "id": "GPA.1", "token": "t0k3n", "state": "pending" }
            ] } }),
            run!(value(purchases::owned().await, |owned| json!(
                owned
                    .iter()
                    .map(|purchase| json!({ "product": purchase.product, "purchased": purchase.is_purchased() }))
                    .collect::<Vec<_>>()
            ))),
        ),
    ]
}

fn event(name: &str, payload: Value) -> NativeEvent {
    NativeEvent { name: name.to_owned(), payload }
}

fn media(event: &NativeEvent) -> Value {
    json!(
        laranative::camera::media(event)
            .iter()
            .map(|media| json!({
                "path": media.path, "mime_type": media.mime_type, "id": media.id, "taken_at": media.taken_at,
                "latitude": media.latitude, "longitude": media.longitude,
            }))
            .collect::<Vec<_>>()
    )
}

fn tap(event: &NativeEvent) -> Value {
    laranative::notifications::tapped(event).map_or(Value::Null, |tap| json!({ "id": tap.id, "data": tap.data }))
}

fn push(event: &NativeEvent) -> Value {
    laranative::push::received(event)
        .map_or(Value::Null, |push| json!({ "title": push.title, "body": push.body, "data": push.data }))
}

/// An event helper's case: its name, the event, and what the helper makes of it.
type EventCase = (&'static str, NativeEvent, fn(&NativeEvent) -> Value);

/// What the event helpers make of events.
/// How many seconds the owner was away, from an event.
fn resumed(event: &NativeEvent) -> Value {
    json!(laranative::system::resumed(event).map(|away| away.as_secs()))
}

fn moved(event: &NativeEvent) -> Value {
    laranative::geolocation::moved(event).map_or(Value::Null, position)
}

fn events() -> Vec<EventCase> {
    use laranative::*;
    vec![
        (
            "camera.media.photo",
            event(
                camera::PHOTO_TAKEN,
                json!({ "path": "/data/p.jpg", "mimeType": "image/jpeg", "id": "photo-1", "takenAt": "2026-12-07T09:00:00Z", "latitude": -36.875, "longitude": 174.75 }),
            ),
            media,
        ),
        (
            "camera.media.files",
            event(
                camera::MEDIA_SELECTED,
                json!({ "id": "pick-1", "files": [{ "path": "/data/a.jpg", "mimeType": "image/jpeg" }, { "path": "" }, { "path": "/data/b.mp4", "mimeType": "video/mp4", "id": "own" }] }),
            ),
            media,
        ),
        ("camera.media.empty", event(camera::PHOTO_TAKEN, json!({ "id": "photo-2" })), media),
        (
            "dialog.button_pressed",
            event(dialog::BUTTON_PRESSED, json!({ "index": 1, "label": "Delete", "id": "delete-7" })),
            |event| {
                json!({
                    "is": event.is(laranative::dialog::BUTTON_PRESSED), "index": event.integer("index"), "id": event.string("id"),
                })
            },
        ),
        ("notifications.tapped", event(notifications::TAPPED, json!({ "id": 7, "data": { "url": "/plants" } })), tap),
        ("notifications.tapped.no_id", event(notifications::TAPPED, json!({ "id": -1 })), tap),
        ("notifications.tapped.other_event", event(laranative::push::RECEIVED, json!({ "id": 7 })), tap),
        (
            "notifications.push",
            event(laranative::push::RECEIVED, json!({ "title": "Hi", "body": "There", "data": { "a": 1 } })),
            push,
        ),
        ("notifications.push.other_event", event(notifications::TAPPED, json!({})), push),
        ("network.came_online", event(network::CHANGED, json!({ "connected": true, "type": "wifi" })), |event| {
            json!(laranative::network::came_online(event))
        }),
        ("network.came_online.offline", event(network::CHANGED, json!({ "connected": false })), |event| {
            json!(laranative::network::came_online(event))
        }),
        ("background.is_run", event(background::RUN, json!({})), |event| json!(laranative::background::is_run(event))),
        ("background.is_run.other_event", event(network::CHANGED, json!({})), |event| {
            json!(laranative::background::is_run(event))
        }),
        ("system.resumed", event(system::RESUMED, json!({ "seconds": 90 })), resumed),
        ("system.resumed.other_event", event(system::PAUSED, json!({})), resumed),
        ("geolocation.moved", event(geolocation::MOVED, location()), moved),
        ("geolocation.moved.unreadable", event(geolocation::MOVED, json!({ "timestamp": 1 })), moved),
        ("geolocation.moved.other_event", event(network::CHANGED, location()), moved),
    ]
}

/// What the plain functions make of their input: (case, input, output).
fn functions() -> Vec<(&'static str, Value, Value)> {
    use laranative::geolocation::{bearing, distance};
    use laranative::links::Associations;

    let auckland = (-36.875, 174.75);
    let wellington = (-41.25, 174.75);
    let associations = Associations {
        android_package: Some("com.laranative.waypoint".to_owned()),
        android_fingerprints: Some(" ab:cd:ef , 01:23:45 ".to_owned()),
        ios_app_ids: Some("TEAM.com.laranative.waypoint, OTHER.com.laranative.waypoint".to_owned()),
        ios_paths: None,
    };
    let some_paths = Associations {
        ios_app_ids: Some("TEAM.com.laranative.dev".to_owned()),
        ios_paths: Some(" /connect, /connect/* ".to_owned()),
        ..Associations::default()
    };
    let none = Associations {
        android_package: Some("com.example".to_owned()),
        android_fingerprints: None,
        ios_app_ids: Some(" ".to_owned()),
        ios_paths: None,
    };
    vec![
        ("geolocation.distance", json!({ "from": auckland, "to": wellington }), json!(distance(auckland, wellington))),
        ("geolocation.bearing", json!({ "from": auckland, "to": wellington }), json!(bearing(auckland, wellington))),
        (
            "geolocation.bearing.east",
            json!({ "from": [0.0, 0.0], "to": [0.0, 1.0] }),
            json!(bearing((0.0, 0.0), (0.0, 1.0))),
        ),
        (
            "links.asset_links",
            json!({ "android_package": "com.laranative.waypoint", "android_fingerprints": " ab:cd:ef , 01:23:45 " }),
            associations.asset_links().unwrap_or_default(),
        ),
        (
            "links.apple_app_site_association",
            json!({ "ios_app_ids": "TEAM.com.laranative.waypoint, OTHER.com.laranative.waypoint" }),
            associations.apple_app_site_association().unwrap_or_default(),
        ),
        (
            "links.apple_app_site_association.paths",
            json!({ "ios_app_ids": "TEAM.com.laranative.dev", "ios_paths": " /connect, /connect/* " }),
            some_paths.apple_app_site_association().unwrap_or_default(),
        ),
        (
            "links.asset_links.unset",
            json!({ "android_package": "com.example" }),
            none.asset_links().unwrap_or_default(),
        ),
        (
            "links.apple_app_site_association.unset",
            json!({ "ios_app_ids": " " }),
            none.apple_app_site_association().unwrap_or_default(),
        ),
    ]
}

/// Native screens, to the JSON the phone draws.
fn screens() -> Vec<(&'static str, Screen)> {
    use view::*;
    vec![
        (
            "places",
            Screen::new("Places")
                .action("add", "Drop a waypoint", submit("/waypoints"))
                .refreshable()
                .child(text("Where you've been.").muted())
                .child(
                    section([
                        item("The waterfall").subtitle("1.2 km north").on(visit("/waypoints/1")),
                        item("The lookout").subtitle("3 km east").on(visit("/waypoints/2")),
                    ])
                    .title("Nearby"),
                ),
        ),
        (
            "every_option",
            Screen::new("Everything")
                .action("share", "Share", open("https://laranative.com"))
                .floating("add", "Add", visit("/new").push())
                .reload_on(laranative::network::CHANGED)
                .reload_on(laranative::camera::PHOTO_TAKEN)
                .message("Saved")
                .dark()
                .accent("#f53003")
                .background("#111110")
                .children::<Node>([
                    text("Title").title().center().bold().lines(2).into(),
                    text("Headline").headline().tone(Tone::Accent).into(),
                    text("Caption").caption().tone(Tone::Danger).into(),
                    text("Success").tone(Tone::Success).into(),
                    text("Warning").tone(Tone::Warning).into(),
                    image("/photos/1.jpg").height(180.0).aspect(1.5).contain().corner(12.0).alt("The lookout").into(),
                    image("https://example.com/me.png").circle().into(),
                    icon("star").size(24.0).tone(Tone::Accent).label("Favourite").into(),
                    row([text("Left"), text("Right")]).spacing(8.0).top().into(),
                    column([text("One"), text("Two")]).spacing(4.0).center().padding(16.0).into(),
                    card([text("In a card")]).on(visit("/card")).into(),
                    section([item("Plain")]).footer("Footnote").into(),
                    section([
                        item("Everything")
                            .subtitle("Sub")
                            .detail("Detail")
                            .icon("map")
                            .chevron(false)
                            .danger()
                            .on(reload()),
                        item("With an image").image(image("/thumbs/1.jpg").circle()).chevron(true),
                    ])
                    .title("Items")
                    .into(),
                    button("Save", submit("/save").method("put")).icon("check").full_width().into(),
                    button("Tonal", back()).tonal().into(),
                    button("Outlined", reload()).outlined().into(),
                    button(
                        "Delete",
                        submit("/delete")
                            .method("delete")
                            .confirm_destructive("Delete?", "It's gone for good.", "Delete")
                            .refresh_parent(),
                    )
                    .plain()
                    .danger()
                    .into(),
                    button("Replace", visit("/elsewhere").replace().confirm("Leave?", "Leave")).into(),
                    toggle("alerts", "Alerts", true).subtitle("Tell me").on(submit("/alerts")).into(),
                    toggle("quiet", "Quiet", false).into(),
                    spacer().size(24.0).into(),
                    spacer().into(),
                    divider().into(),
                    badge("New").into(),
                    badge("Old").tone(Tone::Muted).into(),
                    badge("Plain").tone(Tone::Default).into(),
                    countdown(1_767_225_600).title().bold().center().tone(Tone::Accent).done("Time's up").into(),
                    stopwatch(1_767_222_000).caption().muted().into(),
                    empty("Nothing here")
                        .icon("inbox")
                        .message("Drop one")
                        .button(button("Drop", submit("/drop")))
                        .into(),
                    empty("Bare").into(),
                ]),
        ),
        (
            "form",
            Screen::new("New waypoint")
                .light()
                .message("")
                .child(field("name").label("Name").value("The lookout").placeholder("Where?").error("It's taken"))
                .child(field("email").email())
                .child(field("count").number())
                .child(field("password").password())
                .child(field("code").secret())
                .child(field("note").multiline())
                .child(field("site").url())
                .child(field("tel").phone())
                .child(
                    rich_text("story")
                        .value(serde_json::json!([
                            { "insert": "Day one", "attributes": { "bold": true } },
                            { "insert": "\n", "attributes": { "header": 2 } },
                        ]))
                        .placeholder("What happened?")
                        .save(submit("/waypoints/1/story").method("put"))
                        .error("Too long"),
                )
                .child(rich_text("blank"))
                .child(button("Save", submit("/waypoints"))),
        ),
        (
            "controls",
            Screen::new("Controls")
                .child(
                    select(
                        "size",
                        [choice("s", "Small"), choice("m", "Medium").subtitle("Most pick this").icon("star")],
                    )
                    .label("Size")
                    .value("m")
                    .placeholder("Choose one")
                    .error("Pick one")
                    .on(submit("/size")),
                )
                .child(select("bare", [choice("a", "A")]))
                .child(
                    segmented("range", [choice("week", "Week"), choice("month", "Month")]).value("month").on(reload()),
                )
                .child(segmented("plain", [choice("a", "A")]))
                .child(checkbox("terms", "I agree", true).subtitle("To the terms").on(submit("/terms")))
                .child(checkbox("news", "News", false))
                .child(
                    radio("plan", [choice("free", "Free").subtitle("For now"), choice("pro", "Pro")])
                        .value("pro")
                        .error("Choose a plan")
                        .on(submit("/plan")),
                )
                .child(radio("blank", [choice("x", "X")]))
                .child(
                    slider("distance", 0.0, 50.0)
                        .value(5.0)
                        .step(1.0)
                        .label("Distance")
                        .unit("km")
                        .on(submit("/distance")),
                )
                .child(slider("volume", 0.0, 1.0))
                .child(stepper("guests", "Guests", 2).range(1, 8).step(1).on(submit("/guests")))
                .child(stepper("count", "Count", 0))
                .child(
                    date("on")
                        .label("On")
                        .value("2026-12-08")
                        .min("2026-01-01")
                        .max("2027-12-31")
                        .error("Too late")
                        .on(submit("/on")),
                )
                .child(date("at").time().value("14:30"))
                .child(date("when").date_time())
                .child(
                    chips("tags", [choice("red", "Red").icon("star"), choice("blue", "Blue")])
                        .selected(["red"])
                        .on(reload()),
                )
                .child(chips("one", [choice("a", "A")]).single())
                .child(progress(0.4).label("Uploading").tone(Tone::Accent))
                .child(progress(1.5).circle())
                .child(spinner().label("Loading"))
                .child(disclosure("More", [text("Hidden")]).subtitle("Details").open())
                .child(disclosure("Less", [text("Also hidden")]))
                .child(
                    tabs([tab("list", "List", [text("A list")]).icon("list"), tab("map", "Map", [text("A map")])])
                        .name("view")
                        .value("map")
                        .on(submit("/view")),
                )
                .child(tabs([tab("only", "Only", [text("One")])]))
                .child(pager([text("One"), text("Two")]).name("page").value(1).height(180.0))
                .child(pager([text("Only")]))
                .child(
                    menu(
                        "More",
                        [
                            menu_item("Rename", visit("/rename")).icon("edit"),
                            menu_item("Delete", submit("/delete").method("delete")).danger(),
                        ],
                    )
                    .icon("more"),
                )
                .child(menu("", [menu_item("Share", open("https://laranative.com"))]))
                .child(section([
                    keyed(
                        "note-1",
                        item("A note").menu([menu_item("Pin", submit("/notes/1/pin")).icon("pin")]).swipe([
                            menu_item("Delete", submit("/notes/1").method("delete")).icon("delete").danger(),
                            menu_item("Done", submit("/notes/1/done")).icon("check"),
                        ]),
                    ),
                    keyed("note-2", item("Another")),
                ]))
                .child(keyed("score", text("42").title().animated())),
        ),
        (
            "navigation",
            Screen::new("Quests")
                .tab_bar([
                    tab_item("map", "Quests", "/").selected(),
                    tab_item("star", "Leaderboard", "/leaderboard").badge("2"),
                    tab_item("settings", "Settings", "/settings").badge(""),
                ])
                .action("add", "New quest", visit("/quests/new").sheet())
                .child(button("See the leaderboard", visit("/leaderboard").tab()))
                .child(button("Edit", visit("/quests/1/edit").sheet().confirm("Edit it?", "Edit")))
                .child(button("Settings", visit("/settings").sheet().tab())),
        ),
        (
            "lists",
            Screen::new("Photos")
                .search(search("q").placeholder("Find a photo").value("falls"))
                .child(keyed(
                    "recent",
                    section([item("The falls"), item("The lookout")]).title("Recent").more("/photos?page=2"),
                ))
                .child(section([item("The last")]).more(""))
                .child(
                    grid::<Node>([
                        image("/photos/1.jpg").alt("The falls").on(visit("/photos/1")).into(),
                        image("/photos/2.jpg").aspect(1.0).into(),
                        text("Three across").into(),
                    ])
                    .columns(3)
                    .spacing(4.0),
                )
                .child(grid([text("Two across")]))
                .child(grid([text("One")]).columns(0)),
        ),
        (
            "asking",
            Screen::new("Notes")
                .message("Deleted “Groceries”")
                .message_action("Undo", submit("/notes/1/restore"))
                .child(text("Read the **terms** and [the guide](/guide), or `ask`.").markdown().muted())
                .child(
                    item("Groceries").on(submit("/notes/1/rename").prompt(
                        prompt("Rename the note", "title")
                            .message("Its new name")
                            .placeholder("Title")
                            .value("Groceries")
                            .button("Rename"),
                    )),
                )
                .child(button("Add", submit("/notes").prompt(prompt("New note", "title").value("")))),
        ),
        (
            "media",
            Screen::new("Places")
                .child(
                    map()
                        .center(-36.8485, 174.7633)
                        .zoom(13.0)
                        .height(300.0)
                        .pin(pin(-36.85, 174.76).title("The lookout").subtitle("3 km").on(visit("/places/1")))
                        .pin(pin(-36.86, 174.77)),
                )
                .child(map().pins([pin(-36.85, 174.76).title("Alone")]))
                .child(video("https://laranative.com/intro.mp4").aspect(1.5).autoplay().muted().loops())
                .child(video("/data/recorded.mp4")),
        ),
    ]
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../conformance")
}

/// Check `found` against the file, or write it with `LARANATIVE_BLESS=1`.
fn conform(file: &str, found: &Value) {
    let path = root().join(file);
    if std::env::var_os("LARANATIVE_BLESS").is_some() {
        std::fs::create_dir_all(root()).unwrap();
        std::fs::write(&path, serde_json::to_string_pretty(found).unwrap() + "\n").unwrap();
        return;
    }
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error} (write it with LARANATIVE_BLESS=1)", path.display()));
    let expected: Value = serde_json::from_str(&text).unwrap();
    let (Value::Array(expected), Value::Array(found)) = (&expected, found) else { panic!("{file} isn't a list") };
    for (expected, found) in expected.iter().zip(found) {
        assert_eq!(expected, found, "{file}: case {} differs (bless the change if it's meant)", expected["case"]);
    }
    assert_eq!(expected.len(), found.len(), "{file} has a different set of cases");
}

#[tokio::test]
async fn the_api_does_what_the_conformance_files_say() {
    let recorder = Recorder::default();
    laranative::install(recorder.clone());

    let mut found = Vec::new();
    for (name, answers, run) in calls() {
        {
            let mut phone = recorder.0.lock().unwrap();
            phone.calls.clear();
            phone.answers = serde_json::from_value(answers.clone()).unwrap();
        }
        laranative::phone_changed();
        let returns = run().await;
        let calls = std::mem::take(&mut recorder.0.lock().unwrap().calls);
        found.push(json!({ "case": name, "answers": answers, "calls": calls, "returns": returns }));
    }
    conform("calls.json", &Value::Array(found));

    let found = events()
        .into_iter()
        .map(|(name, event, helper)| {
            json!({ "case": name, "event": { "name": event.name, "payload": event.payload }, "returns": helper(&event) })
        })
        .collect();
    conform("events.json", &Value::Array(found));

    let found = functions()
        .into_iter()
        .map(|(name, input, returns)| json!({ "case": name, "input": input, "returns": returns }))
        .collect();
    conform("functions.json", &Value::Array(found));

    let found =
        screens().into_iter().map(|(name, screen)| json!({ "case": name, "screen": screen.to_json() })).collect();
    conform("screens.json", &Value::Array(found));
}

/// Each screen, written as markup in `conformance/markup`, is the screen its builders make.
#[test]
fn markup_makes_the_screens_the_builders_do() {
    for (name, screen) in screens() {
        let path = root().join("markup").join(format!("{name}.html"));
        let markup = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let made = Screen::from_markup(&markup).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        assert_eq!(made.to_json(), screen.to_json(), "{} isn't the screen `{name}`", path.display());
    }
}
