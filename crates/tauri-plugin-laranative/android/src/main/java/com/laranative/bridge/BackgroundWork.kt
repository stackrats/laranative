package com.laranative.bridge

import android.content.Context
import android.util.Log
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.Worker
import androidx.work.WorkerParameters
import com.laranative.bridge.functions.Device
import com.laranative.bridge.functions.Network
import org.json.JSONObject
import java.util.concurrent.TimeUnit

private const val TAG = "LaraNativeBackground"
private const val WORK = "laranative-background"
private const val RUN = "LaraNative\\Background\\Run"

/**
 * The app's time in the background, once the phone is online: `Background.WhenOnline` asks for
 * it, and WorkManager runs it, even after the app has closed.
 *
 * When the app is running in this process, its listeners hear `LaraNative\Background\Run` there.
 * Otherwise the work loads the app's library and runs the application without its activity: the
 * library's `background!` function starts it, runs its listeners and queue, and stops it.
 */
class BackgroundWork(context: Context, parameters: WorkerParameters) : Worker(context, parameters) {
    override fun doWork(): Result {
        if (EventSink.channel != null) {
            Log.i(TAG, "The app is running: its listeners run there")
            EventSink.send(RUN, "{}")
            return Result.success()
        }

        if (!loadLibrary(applicationContext)) return Result.failure()
        BackgroundFunctions.context = applicationContext
        Https.start(applicationContext)
        val failed = try {
            BackgroundRust.run(applicationContext.dataDir.absolutePath)
        } catch (error: UnsatisfiedLinkError) {
            Log.e(TAG, "The app's library has no background work: add laranative_runtime::background!", error)
            return Result.failure()
        }
        if (failed == null) return Result.success()
        Log.e(TAG, "The background work failed: $failed")
        return if (runAttemptCount < 3) Result.retry() else Result.failure()
    }

    companion object {
        /** Run the work once the phone is online. Asking again before then asks once. */
        fun whenOnline(context: Context) {
            val request = OneTimeWorkRequestBuilder<BackgroundWork>()
                .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build())
                .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
                .build()
            WorkManager.getInstance(context).enqueueUniqueWork(WORK, ExistingWorkPolicy.KEEP, request)
        }

        /**
         * Load the app's library, as Tauri's generated `Rust` object does, beside the app's
         * launcher activity: its static initialiser calls `System.loadLibrary` with the library's
         * name.
         */
        private fun loadLibrary(context: Context): Boolean {
            val activity = context.packageManager.getLaunchIntentForPackage(context.packageName)?.component?.className
            val rust = activity?.substringBeforeLast('.', "")?.let { "$it.Rust" }
            return try {
                Class.forName(rust ?: return false, true, context.classLoader)
                true
            } catch (error: ReflectiveOperationException) {
                Log.e(TAG, "Couldn't load the app's library through $rust", error)
                false
            } catch (error: LinkageError) {
                Log.e(TAG, "Couldn't load the app's library through $rust", error)
                false
            }
        }
    }
}

/** The app's library, which `laranative_runtime::background!` gives `run`. */
object BackgroundRust {
    /** Start the application in `dataDir`, run its background work, stop it: null, or what went wrong. */
    @JvmStatic
    external fun run(dataDir: String): String?

    /** The application's native calls while `run` runs, from Rust: see [BackgroundFunctions.call]. */
    @JvmStatic
    fun call(name: String, parametersJson: String): String = BackgroundFunctions.call(name, parametersJson)
}

/** The native functions the application may call in the background: those that need no screen. */
object BackgroundFunctions {
    @Volatile
    var context: Context? = null

    private fun function(context: Context, name: String): NativeFunction? = when (name) {
        "SecureStorage.Get" -> SecureStorageFunctions.Get(context)
        "SecureStorage.Set" -> SecureStorageFunctions.Set(context)
        "SecureStorage.Delete" -> SecureStorageFunctions.Delete(context)
        "Network.Status" -> NativeFunction { Network(context).status() }
        "Device.GetId" -> NativeFunction { Device(context).id() }
        "Device.GetInfo" -> NativeFunction { Device(context).info() }
        "Device.GetBatteryInfo" -> NativeFunction { Device(context).battery() }
        "Background.WhenOnline" -> WhenOnline(context)
        "Background.Finished" -> Finished
        else -> null
    }

    /**
     * A native call from Rust, as JSON: `{"result": …}`, `{"error": {"code", "message"}}`, or
     * `{"unavailable": true}` for one that needs the app's screens.
     */
    fun call(name: String, parametersJson: String): String {
        val context = context ?: return JSONObject().put("unavailable", true).toString()
        val function = function(context, name) ?: return JSONObject().put("unavailable", true).toString()
        val parameters = try {
            JSONObject(parametersJson)
        } catch (error: Exception) {
            // No parameters...
            JSONObject()
        }
        return try {
            JSONObject().put("result", function.call(parameters)).toString()
        } catch (error: NativeError) {
            failure(error.code, error.message)
        } catch (error: Exception) {
            Log.e(TAG, "$name failed", error)
            failure("UNKNOWN_ERROR", "Unexpected error: ${error.message}")
        }
    }

    private fun failure(code: String, message: String) =
        JSONObject().put("error", JSONObject().put("code", code).put("message", message)).toString()

    /** `Background.WhenOnline`: the app's time in the background, once the phone is online. */
    class WhenOnline(private val context: Context) : NativeFunction {
        override fun call(parameters: JSONObject): JSONObject {
            BackgroundWork.whenOnline(context.applicationContext)
            return JSONObject().put("scheduled", true)
        }
    }

    /** `Background.Finished`: the runtime is done with a run. WorkManager needs no word of it. */
    object Finished : NativeFunction {
        override fun call(parameters: JSONObject): JSONObject = JSONObject()
    }
}
