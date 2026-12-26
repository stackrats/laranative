package com.laranative.bridge

import android.content.Context
import android.util.Log

private const val TAG = "LaraNativeHttps"

/**
 * HTTPS from the app's Rust, such as `laravel::http::client`'s. It asks Android which certificates to
 * trust, through Java ([org.rustls.platformverifier.CertificateVerifier]), so it has to be told where
 * Java is before the application starts: the first call without it would panic.
 */
internal object Https {
    fun start(context: Context) {
        try {
            setUp(context.applicationContext)
        } catch (error: UnsatisfiedLinkError) {
            // An application in another language: Go's HTTPS finds Android's certificates by itself.
            Log.d(TAG, "The app's library has no use for Android's certificates")
        }
    }

    /** In Rust: `laranative-runtime`'s `https.rs`. */
    @JvmStatic
    private external fun setUp(context: Context)
}
