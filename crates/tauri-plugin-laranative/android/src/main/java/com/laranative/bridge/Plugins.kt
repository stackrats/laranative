package com.laranative.bridge

import androidx.fragment.app.FragmentActivity
import com.laranative.bridge.functions.AppSettings
import com.laranative.bridge.functions.Browser
import com.laranative.bridge.functions.Camera
import com.laranative.bridge.functions.Clipboard
import com.laranative.bridge.functions.Device
import com.laranative.bridge.functions.Dialogs
import com.laranative.bridge.functions.Files
import com.laranative.bridge.functions.Microphone
import com.laranative.bridge.functions.Network
import com.laranative.bridge.functions.Share
import com.laranative.bridge.functions.onMain
import org.json.JSONObject

/**
 * The bridge functions every app has, by the names `laranative-catalog` gives them, working with
 * [activity]: registered again when the app's activity changes, before any plugin's, so their names
 * are LaraNative's. What they keep between calls, such as a recording under way, they keep apart
 * from the activity.
 */
fun registerNativeFunctions(activity: FragmentActivity) {
    fun register(name: String, function: NativeFunction) = NativeFunctions.register(name, LARANATIVE, function)

    val appContext = activity.applicationContext

    val dialogs = Dialogs(activity)
    register("Dialog.Alert") { dialogs.alert(it) }
    register("Dialog.Toast") { dialogs.toast(it) }

    val device = Device(appContext)
    register("Device.GetId") { device.id() }
    register("Device.GetInfo") { device.info() }
    register("Device.GetBatteryInfo") { device.battery() }
    register("Device.Vibrate") { device.vibrate() }
    register("Device.Flashlight") { device.flashlight(it) }
    register("Device.ToggleFlashlight") { device.toggleFlashlight() }

    val camera = Camera(activity)
    register("Camera.GetPhoto") { camera.photo(it) }
    register("Camera.RecordVideo") { camera.video(it) }
    register("Camera.PickMedia") { camera.pick(it) }

    val share = Share(activity)
    register("Share.Url") { share.url(it) }
    register("Share.File") { share.file(it) }

    val files = Files(appContext)
    register("File.Move") { files.move(it) }
    register("File.Copy") { files.copy(it) }

    val microphone = Microphone(activity)
    register("Microphone.Start") { microphone.start(it) }
    register("Microphone.Stop") { microphone.stop() }
    register("Microphone.Pause") { microphone.pause() }
    register("Microphone.Resume") { microphone.resume() }
    register("Microphone.GetStatus") { microphone.status() }
    register("Microphone.GetLevel") { microphone.level() }
    register("Microphone.GetRecording") { microphone.recording() }

    val browser = Browser(activity)
    register("Browser.Open") { browser.open(it) }
    register("Browser.OpenInApp") { browser.openInApp(it) }
    register("Browser.OpenAuth") { browser.openAuth(it) }

    val clipboard = Clipboard(activity)
    register("Clipboard.WriteText") { clipboard.write(it) }
    register("Clipboard.ReadText") { clipboard.read() }

    val network = Network(appContext)
    register("Network.Status") { network.status() }

    val settings = AppSettings(activity)
    register("System.OpenAppSettings") { settings.open() }

    // The phone's own pickers and screens, which answer once the owner's done, and the app's window...
    val system = SystemUi(activity)
    register("File.Pick") { system.pickFiles(it) }
    register("File.Open") { system.openFile(it) }
    register("Contacts.Pick") { system.pickContact(it) }
    register("Calendar.Add") { system.addEvent(it) }
    register("System.KeepAwake") { system.keepAwake(it) }
    register("System.Orientation") { system.orientation(it) }
    register("System.PrivacyScreen") { system.privacyScreen(it) }

    // ...voice recordings, played back...
    register("Audio.Play") { NativeAudio.play(it) }
    register("Audio.Stop") {
        onMain { NativeAudio.stop() }
        JSONObject()
    }

    // Time in the background, once the phone is online...
    register("Background.WhenOnline", BackgroundFunctions.WhenOnline(appContext))
    register("Background.Finished", BackgroundFunctions.Finished)

    // ...and secrets, in the Android Keystore.
    register("SecureStorage.Set", SecureStorageFunctions.Set(appContext))
    register("SecureStorage.Get", SecureStorageFunctions.Get(appContext))
    register("SecureStorage.Delete", SecureStorageFunctions.Delete(appContext))
}
