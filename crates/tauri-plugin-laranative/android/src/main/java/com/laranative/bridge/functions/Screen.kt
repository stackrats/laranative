package com.laranative.bridge.functions

import android.content.Context
import android.content.pm.PackageManager
import android.os.Handler
import android.os.Looper
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.contract.ActivityResultContract
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.ContextCompat
import androidx.fragment.app.FragmentActivity
import com.laranative.bridge.NativeError
import java.util.concurrent.ExecutionException
import java.util.concurrent.FutureTask
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException
import java.util.concurrent.atomic.AtomicInteger

// What bridge functions share for working with the app's screen: its main thread, the screens
// other apps show over it (the camera, the pickers), and the permission prompts.

private val main = Handler(Looper.getMainLooper())
private val launches = AtomicInteger()

/**
 * Run [block] on the main thread and wait for it: what it returns, or what it throws. Waits ten
 * seconds at most, in case the main thread is busy waiting for something else.
 */
internal fun <T> onMain(block: () -> T): T {
    if (Looper.myLooper() == Looper.getMainLooper()) return block()
    val task = FutureTask(block)
    main.post(task)
    return try {
        task.get(10, TimeUnit.SECONDS)
    } catch (error: ExecutionException) {
        throw error.cause ?: error
    } catch (error: TimeoutException) {
        throw NativeError("BUSY", "The app's screen didn't answer in time")
    }
}

/**
 * Start what [contract] makes of [input], such as the camera, over the app, and hear its result
 * once, on the main thread. Call it on the main thread.
 */
internal fun <I, O> FragmentActivity.launch(contract: ActivityResultContract<I, O>, input: I, done: (O) -> Unit) {
    lateinit var launcher: ActivityResultLauncher<I>
    launcher = activityResultRegistry.register("laranative-${launches.incrementAndGet()}", contract) { result ->
        launcher.unregister()
        done(result)
    }
    try {
        launcher.launch(input)
    } catch (error: Exception) {
        launcher.unregister()
        throw error
    }
}

/**
 * Whether the app may use [permission], asking the owner first when it hasn't been asked, or was
 * refused once. Waits for the answer, so it's never called on the main thread.
 */
internal fun FragmentActivity.allows(permission: String): Boolean {
    if (granted(permission)) return true
    check(Looper.myLooper() != Looper.getMainLooper()) { "Permissions are asked off the main thread" }
    val answer = LinkedBlockingQueue<Boolean>(1)
    onMain { launch(ActivityResultContracts.RequestPermission(), permission) { answer.offer(it) } }
    // The prompt can be left open, or the activity closed under it: a refusal, in the end.
    return answer.poll(5, TimeUnit.MINUTES) ?: false
}

/** [permissions], asked together as [allows] asks one: each, and whether it's granted. */
internal fun FragmentActivity.asks(permissions: List<String>): Map<String, Boolean> {
    val missing = permissions.filter { !granted(it) }
    if (missing.isNotEmpty()) {
        check(Looper.myLooper() != Looper.getMainLooper()) { "Permissions are asked off the main thread" }
        val answer = LinkedBlockingQueue<Map<String, Boolean>>(1)
        onMain {
            launch(ActivityResultContracts.RequestMultiplePermissions(), missing.toTypedArray()) { answer.offer(it) }
        }
        answer.poll(5, TimeUnit.MINUTES)
    }
    return permissions.associateWith { granted(it) }
}

internal fun Context.granted(permission: String): Boolean =
    ContextCompat.checkSelfPermission(this, permission) == PackageManager.PERMISSION_GRANTED

/** Whether the app's manifest asks for [permission]: Android refuses one it doesn't, unasked. */
internal fun Context.declares(permission: String): Boolean = try {
    @Suppress("DEPRECATION")
    packageManager.getPackageInfo(packageName, PackageManager.GET_PERMISSIONS)
        .requestedPermissions?.contains(permission) == true
} catch (error: PackageManager.NameNotFoundException) {
    false
}
