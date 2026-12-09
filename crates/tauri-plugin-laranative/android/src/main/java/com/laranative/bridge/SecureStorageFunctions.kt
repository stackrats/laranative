package com.laranative.bridge

import android.content.Context
import android.content.SharedPreferences
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.util.Log
import org.json.JSONObject
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Strings the app keeps secret, such as tokens: `SecureStorage.Set`, `.Get` and `.Delete`. Each
 * value is encrypted with an AES-GCM key that never leaves the Android Keystore, and kept in
 * SharedPreferences. iOS keeps them in the Keychain.
 */
object SecureStorageFunctions {
    private const val NAME = "laranative.secure-storage"
    private const val KEYSTORE = "AndroidKeyStore"
    private const val TRANSFORMATION = "AES/GCM/NoPadding"
    private const val IV_BYTES = 12
    private const val TAG_BITS = 128

    /** Parameters: key, value (strings). Returns success: true. */
    class Set(private val context: Context) : NativeFunction {
        override fun call(parameters: JSONObject): JSONObject {
            val key = key(parameters)
            val value = parameters.opt("value") as? String ?: throw NativeError.invalid("value is required")

            if (!preferences(context).edit().putString(key, encrypt(key, value)).commit()) {
                throw NativeError("SAVE_FAILED", "the value couldn't be saved")
            }
            return JSONObject().put("success", true)
        }
    }

    /** Parameters: key. Returns value: the string, or null when there's none. */
    class Get(private val context: Context) : NativeFunction {
        override fun call(parameters: JSONObject): JSONObject {
            val key = key(parameters)
            val stored = preferences(context).getString(key, null)
                ?: return JSONObject().put("value", JSONObject.NULL)

            val value = try {
                decrypt(key, stored)
            } catch (error: Exception) {
                // Restored from a backup onto another phone, whose Keystore hasn't the key, or the
                // key was lost: the value can't be read any more, so it's as good as gone...
                Log.w("SecureStorage", "The value of $key can't be decrypted", error)
                null
            }
            return JSONObject().put("value", value ?: JSONObject.NULL)
        }
    }

    /** Parameters: key. Returns success: true, whether or not there was a value. */
    class Delete(private val context: Context) : NativeFunction {
        override fun call(parameters: JSONObject): JSONObject {
            val key = key(parameters)

            if (!preferences(context).edit().remove(key).commit()) {
                throw NativeError("DELETE_FAILED", "the value couldn't be deleted")
            }
            return JSONObject().put("success", true)
        }
    }

    private fun key(parameters: JSONObject): String = (parameters.opt("key") as? String)?.takeIf { it.isNotEmpty() }
        ?: throw NativeError.invalid("key is required")

    private fun preferences(context: Context): SharedPreferences =
        context.applicationContext.getSharedPreferences(NAME, Context.MODE_PRIVATE)

    // The key name is the ciphertext's associated data, so a value can't be passed off as another
    // key's by copying it across.
    private fun encrypt(key: String, value: String): String {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, secretKey())
        cipher.updateAAD(key.toByteArray(Charsets.UTF_8))
        val sealed = cipher.iv + cipher.doFinal(value.toByteArray(Charsets.UTF_8))
        return Base64.encodeToString(sealed, Base64.NO_WRAP)
    }

    private fun decrypt(key: String, stored: String): String {
        val sealed = Base64.decode(stored, Base64.NO_WRAP)
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.DECRYPT_MODE, secretKey(), GCMParameterSpec(TAG_BITS, sealed, 0, IV_BYTES))
        cipher.updateAAD(key.toByteArray(Charsets.UTF_8))
        return String(cipher.doFinal(sealed, IV_BYTES, sealed.size - IV_BYTES), Charsets.UTF_8)
    }

    /** The Keystore's key, made the first time it's needed. */
    @Synchronized
    private fun secretKey(): SecretKey {
        val keyStore = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        (keyStore.getKey(NAME, null) as? SecretKey)?.let { return it }

        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
        generator.init(
            KeyGenParameterSpec.Builder(NAME, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return generator.generateKey()
    }
}
