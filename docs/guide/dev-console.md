# The dev console

While `laranative dev` runs, the dev console shows what the app is doing: its requests, native calls, logs and builds, and the phones and emulators to run it on. This page covers what's in it, and the device tools.

## Opening it

`laranative dev` opens it in your browser, at `http://localhost:8000/_laranative`. It answers your computer only. It's light or dark, as your computer is.

## What it shows

It records what the app does, live, and keeps it across the app's restarts:

- **Whether the app is building, running or failed**, with the compiler's errors when a build fails.
- **Connect** pairs the phone with this project. **Copy link** copies the full private pairing link. **Get the app** offers an install code when a local APK is available. [Pairing and troubleshooting](dev-mode.md#connecting-a-phone)
- **The connected phone.**
- **Requests**: each one's method, path, status and time, whether it was Inertia's, and where redirects went. A native screen's taps are requests, so they show here too.
- **Native calls**: each call to the phone, and its result, and the events the phone sent.
- **Console**: what the phone's WebView printed, such as `console.log`, uncaught errors with their stack, and failed loads. LaraNative Dev sends it through the encrypted preview connection over Wi-Fi or USB.
- **Logs**: the app's log, its information, warnings and errors.

Click any entry for its details. The problems seen most are explained, with what to do.

## Devices

Devices lists the Android phones and emulators that `adb` sees over USB or wireless debugging, and the debug apps on them. It lists the iPhones plugged in too, and whether they [use the cable](dev-mode.md#over-usb). On a Mac it also lists booted iPhone simulators.

- **Preview** shows the device screen live. On Android you can tap, swipe, type and use the phone's Back and Home controls in the preview. On iOS, the console shows the simulator screen and you interact with it in the Simulator app.
- **DevTools**: Chrome's DevTools for the app's WebView (Elements, Console, Network and Sources), in the version that matches it. That's for an app's web pages; its native screens show under Requests and Native calls instead.
- **Open in LaraNative Dev** sends the pairing link to the device. Check the address and approve it on first use.
- **Install LaraNative Dev** uses a locally built APK. **Start** launches an emulator set up in Android Studio.
- **Pair a phone over Wi-Fi**: a code for the phone's Settings → Developer options → Wireless debugging → Pair device with QR code, on Android 11 and later. The phone then shows under Devices without a cable, and reconnects by itself while wireless debugging is on.

## Crashes

When the app panics on the phone, what happened, where, and the backtrace are written to `storage/logs/crash.log`, in the app's data, as the phone's own log is gone by the time anyone asks. The app's next start reports it in its log.

## The app's log on the phone

For an app installed on an Android phone, outside dev mode:

```sh
laranative logs android
```

follows the app's log, its WebView's console and its crashes, waiting for it to start and following it across restarts. With more than one phone connected, `--device <serial>` picks one.
