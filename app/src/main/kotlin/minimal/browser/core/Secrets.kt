package minimal.browser.core

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.GeneralSecurityException
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Passwords and keys, encrypted with a key that never leaves the device's key store. Nothing here
 * is synchronised.
 */
class Secrets(context: Context) {
    private val file = context.getSharedPreferences("secrets", Context.MODE_PRIVATE)

    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(ALIAS, null) as SecretKey?)?.let { return it }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply {
            init(
                KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setKeySize(256).build()
            )
        }.generateKey()
    }

    /** `null` if there is none, or if it cannot be decrypted any more. */
    @Synchronized operator fun get(name: String): String? {
        val data = Base64.decode(file.getString(name, null) ?: return null, Base64.NO_WRAP)
        return try {
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, data, 0, NONCE))
            cipher.updateAAD(name.toByteArray())
            String(cipher.doFinal(data, NONCE, data.size - NONCE))
        } catch (_: GeneralSecurityException) {
            null
        }
    }

    @Synchronized operator fun set(name: String, value: String?) {
        if (value == null) return file.edit().remove(name).apply()
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, key())
        cipher.updateAAD(name.toByteArray())
        val data = cipher.iv + cipher.doFinal(value.toByteArray())
        file.edit().putString(name, Base64.encodeToString(data, Base64.NO_WRAP)).apply()
    }

    private companion object {
        const val ALIAS = "secrets"
        const val TRANSFORMATION = "AES/GCM/NoPadding"
        const val NONCE = 12
    }
}
