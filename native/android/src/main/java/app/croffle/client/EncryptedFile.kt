package app.croffle.client

import java.io.File
import java.io.IOException
import java.security.MessageDigest
import javax.crypto.Cipher
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** One private file per name. The name (including the exact engine origin for
 * device keys) is authenticated, not just used to find the file. */
internal class EncryptedFile(directory: File, name: String) {
    private val aad = "croffle.secret.v1:$name".toByteArray()
    private val path = File(directory, MessageDigest.getInstance("SHA-256").digest(aad).toHexString())
    private val draft = File(directory, "${path.name}.new")

    init {
        // An unavailable directory must not look like a fresh installation.
        if (!directory.isDirectory || !directory.canRead() || !directory.canWrite()) throw IOException()
    }

    fun read(key: SecretKey): String? {
        if (!path.exists()) return null
        val size = path.length()
        if (size !in (IV_BYTES + TAG_BYTES).toLong()..MAX_BYTES) throw IOException()
        val bytes = path.readBytes()
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(TAG_BYTES * 8, bytes, 0, IV_BYTES))
        cipher.updateAAD(aad)
        val plaintext = cipher.doFinal(bytes, IV_BYTES, bytes.size - IV_BYTES)
        return try {
            plaintext.decodeToString(throwOnInvalidSequence = true)
        } finally {
            plaintext.fill(0)
        }
    }

    fun write(key: SecretKey, value: String) {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        // Android Keystore generates and enforces a fresh IV for each write.
        cipher.init(Cipher.ENCRYPT_MODE, key)
        cipher.updateAAD(aad)
        val iv = cipher.iv
        val plaintext = value.toByteArray()
        val encrypted = try {
            cipher.doFinal(plaintext)
        } finally {
            plaintext.fill(0)
        }
        if (iv.size != IV_BYTES || iv.size + encrypted.size > MAX_BYTES) throw IOException()
        // POSIX rename within one directory replaces the old record atomically.
        // Unlike AtomicFile.finishWrite, a failed sync or replace must throw.
        try {
            draft.outputStream().use {
                it.write(iv)
                it.write(encrypted)
                it.fd.sync()
            }
            if (!draft.renameTo(path)) throw IOException()
        } finally {
            if (draft.exists() && !draft.delete()) throw IOException()
        }
    }

    fun delete() {
        if (draft.exists() && !draft.delete()) throw IOException()
        if (path.exists() && !path.delete()) throw IOException()
    }

    private companion object {
        const val TRANSFORMATION = "AES/GCM/NoPadding"
        const val IV_BYTES = 12
        const val TAG_BYTES = 16
        const val MAX_BYTES = 64L * 1024
    }
}
