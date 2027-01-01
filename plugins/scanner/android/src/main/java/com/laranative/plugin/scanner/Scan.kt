package com.laranative.plugin.scanner

import android.app.Dialog
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.util.Size
import android.view.Gravity
import android.view.WindowManager
import android.widget.Button
import android.widget.FrameLayout
import androidx.camera.core.CameraSelector
import androidx.camera.core.ExperimentalGetImage
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.Preview
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.core.content.ContextCompat
import androidx.fragment.app.FragmentActivity
import com.google.mlkit.vision.barcode.BarcodeScanning
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.common.InputImage
import com.laranative.bridge.Reply
import org.json.JSONObject
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger

/**
 * A scan: the back camera, full screen over [activity], until a code is read, the owner cancels, or
 * two minutes pass. It answers [reply] once, then tells [ended]. Made and used on the main thread.
 */
internal class Scan(private val activity: FragmentActivity, private val reply: Reply, private val ended: () -> Unit) {
    private var dismiss: (() -> Unit)? = null

    @androidx.annotation.OptIn(markerClass = [ExperimentalGetImage::class])
    fun start() {
        if (activity.isFinishing || activity.isDestroyed) {
            ended()
            reply.fail("UNAVAILABLE", "The app's screen isn't available for scanning")
            return
        }
        val main = ContextCompat.getMainExecutor(activity)
        val analysisExecutor = Executors.newSingleThreadExecutor()
        val scanner = BarcodeScanning.getClient()
        val dialog = Dialog(activity, android.R.style.Theme_Material_NoActionBar_Fullscreen)
        val view = PreviewView(activity)
        // CameraX's own choice, 640 by 480, is too coarse for a barcode's thin lines...
        val resolution = ResolutionSelector.Builder().setResolutionStrategy(
            ResolutionStrategy(Size(1280, 720), ResolutionStrategy.FALLBACK_RULE_CLOSEST_HIGHER_THEN_LOWER),
        ).build()
        val analysis = ImageAnalysis.Builder().setResolutionSelector(resolution)
            .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST).build()
        val preview = Preview.Builder().build().also { it.surfaceProvider = view.surfaceProvider }
        val provider = ProcessCameraProvider.getInstance(activity)
        val handler = android.os.Handler(android.os.Looper.getMainLooper())
        val finished = AtomicBoolean(false)
        val scannerClosed = AtomicBoolean(false)
        val activeFrames = AtomicInteger(0)
        var camera: ProcessCameraProvider? = null
        val reads = Reads()
        lateinit var timeout: Runnable

        fun closeScanner() {
            if (scannerClosed.compareAndSet(false, true)) {
                runCatching { scanner.close() }
            }
        }

        fun finish(code: Barcode? = null, error: String? = null) {
            if (!finished.compareAndSet(false, true)) return
            dismiss = null
            ended()
            handler.removeCallbacks(timeout)
            analysis.clearAnalyzer()
            runCatching { camera?.unbind(preview, analysis) }
            analysisExecutor.shutdown()
            if (activeFrames.get() == 0) closeScanner()
            if (!activity.isDestroyed && dialog.isShowing) {
                runCatching { dialog.dismiss() }
            }
            when {
                error != null -> reply.fail("SCAN_FAILED", error)

                code != null -> reply.answer(
                    JSONObject().put("content", code.rawValue).put("format", format(code.format)),
                )

                else -> reply.fail("CANCELLED", "Scan cancelled")
            }
        }
        dismiss = { finish() }
        timeout = Runnable { finish() }
        handler.postDelayed(timeout, 120_000)
        dialog.setOnDismissListener { finish() }
        val content = FrameLayout(activity).apply {
            setBackgroundColor(Color.BLACK)
            addView(view, FrameLayout.LayoutParams(-1, -1))
            addView(
                Button(activity).apply {
                    // In sentence case, as the phone's own camera says it, over the picture...
                    text = activity.getString(com.laranative.bridge.R.string.laranative_cancel)
                    isAllCaps = false
                    textSize = 16f
                    setTextColor(Color.WHITE)
                    val density = resources.displayMetrics.density
                    background = GradientDrawable().apply {
                        cornerRadius = 24 * density
                        setColor(Color.argb(160, 0, 0, 0))
                    }
                    val (across, down) = (28 * density).toInt() to (12 * density).toInt()
                    setPadding(across, down, across, down)
                    setOnClickListener { finish() }
                },
                FrameLayout.LayoutParams(-2, -2, Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL).apply {
                    bottomMargin = (48 * resources.displayMetrics.density).toInt()
                },
            )
        }
        dialog.setContentView(content)
        if (activity.isFinishing || activity.isDestroyed) {
            finish(error = "The app's screen closed before the scanner opened")
            return
        }
        try {
            dialog.show()
            dialog.window?.setLayout(WindowManager.LayoutParams.MATCH_PARENT, WindowManager.LayoutParams.MATCH_PARENT)
        } catch (error: Exception) {
            finish(error = "The scanner couldn't open: ${error.message}")
            return
        }

        analysis.setAnalyzer(analysisExecutor) { frame ->
            val image = frame.image
            if (image == null || finished.get()) {
                frame.close()
                return@setAnalyzer
            }
            activeFrames.incrementAndGet()
            if (finished.get()) {
                frame.close()
                if (activeFrames.decrementAndGet() == 0) closeScanner()
                return@setAnalyzer
            }
            try {
                scanner.process(InputImage.fromMediaImage(image, frame.imageInfo.rotationDegrees))
                    .addOnCompleteListener(main) { task ->
                        frame.close()
                        if (!finished.get()) {
                            if (!task.isSuccessful) {
                                finish(
                                    error = task.exception?.message ?: "The scanner couldn't read the camera",
                                )
                            } else {
                                reads.agreed(task.result)?.let { finish(it) }
                            }
                        }
                        if (activeFrames.decrementAndGet() == 0 && finished.get()) closeScanner()
                    }
            } catch (_: Exception) {
                frame.close()
                if (activeFrames.decrementAndGet() == 0 && finished.get()) closeScanner()
            }
        }
        provider.addListener({
            if (!finished.get()) {
                if (activity.isFinishing || activity.isDestroyed) {
                    finish()
                    return@addListener
                }
                try {
                    val availableCamera = provider.get()
                    camera = availableCamera
                    availableCamera.bindToLifecycle(activity, CameraSelector.DEFAULT_BACK_CAMERA, preview, analysis)
                } catch (_: Exception) {
                    finish(error = "The back camera couldn't start")
                }
            }
        }, main)
    }

    fun cancel() {
        dismiss?.invoke()
    }

    /**
     * What the frames so far have read. A plain barcode has no error correction, so one that's far
     * off or moving can read as another number that looks right: a few frames running have to agree.
     */
    private class Reads {
        private var last: Pair<Int, String>? = null
        private var times = 0

        /** The code to answer with, once it's certain. */
        fun agreed(codes: List<Barcode>): Barcode? {
            val read = codes.filter { !it.rawValue.isNullOrBlank() }
            val code = read.firstOrNull { it.key() == last } ?: read.firstOrNull() ?: return null
            times = if (code.key() == last) times + 1 else 1
            last = code.key()
            return code.takeIf { it.format in CORRECTED || times >= AGREEING_FRAMES }
        }

        private fun Barcode.key() = format to rawValue.orEmpty()

        private companion object {
            const val AGREEING_FRAMES = 3
            val CORRECTED = setOf(
                Barcode.FORMAT_QR_CODE,
                Barcode.FORMAT_DATA_MATRIX,
                Barcode.FORMAT_PDF417,
                Barcode.FORMAT_AZTEC,
            )
        }
    }

    private fun format(value: Int) = when (value) {
        Barcode.FORMAT_QR_CODE -> "QR_CODE"
        Barcode.FORMAT_EAN_13 -> "EAN_13"
        Barcode.FORMAT_EAN_8 -> "EAN_8"
        Barcode.FORMAT_UPC_A -> "UPC_A"
        Barcode.FORMAT_UPC_E -> "UPC_E"
        Barcode.FORMAT_CODE_128 -> "CODE_128"
        Barcode.FORMAT_CODE_39 -> "CODE_39"
        Barcode.FORMAT_CODE_93 -> "CODE_93"
        Barcode.FORMAT_CODABAR -> "CODABAR"
        Barcode.FORMAT_DATA_MATRIX -> "DATA_MATRIX"
        Barcode.FORMAT_ITF -> "ITF"
        Barcode.FORMAT_PDF417 -> "PDF_417"
        Barcode.FORMAT_AZTEC -> "AZTEC"
        else -> "UNKNOWN"
    }
}
