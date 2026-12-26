package app.croffle.client

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.security.KeyStore
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey

/** The activity and Firebase service run in the same process. Serialize their
 * access, including the first use of the wrapping key before pairing. */
internal object Secrets {
    private const val PROVIDER = "AndroidKeyStore"
    private const val ALIAS = "app.croffle.client.secrets.v1"

    private val key: SecretKey by lazy {
        val store = KeyStore.getInstance(PROVIDER).apply { load(null) }
        val existing = store.getKey(ALIAS, null)
        if (existing != null) {
            existing as SecretKey
        } else {
            val purposes = KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
            val spec = KeyGenParameterSpec.Builder(ALIAS, purposes)
                .setKeySize(256)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .build()
            KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, PROVIDER).run {
                init(spec)
                generateKey()
            }
        }
    }

    @Synchronized
    fun read(context: Context, name: String): String? =
        EncryptedFile(context.noBackupFilesDir, name).read(key)

    @Synchronized
    fun write(context: Context, name: String, value: String?) {
        val entry = EncryptedFile(context.noBackupFilesDir, name)
        if (value == null) entry.delete() else entry.write(key, value)
    }
}
