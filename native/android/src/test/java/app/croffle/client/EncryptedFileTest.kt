package app.croffle.client

import java.io.File
import java.io.IOException
import java.security.GeneralSecurityException
import javax.crypto.KeyGenerator
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class EncryptedFileTest {
    @get:Rule val folder = TemporaryFolder()
    private val key = KeyGenerator.getInstance("AES").apply { init(256) }.generateKey()
    private val name = "device:https://engine.example.com"

    @Test
    fun interruptedReplacementDoesNotLoseTheOldKeyAndDeletionRemovesBothFiles() {
        val entry = EncryptedFile(folder.root, name)
        assertNull(entry.read(key))
        entry.write(key, "first example value")
        val file = folder.root.listFiles()!!.single()
        assertFalse(file.readText().contains("first example value"))
        val draft = File(folder.root, "${file.name}.new")
        draft.writeBytes(byteArrayOf(1, 2))
        assertEquals("first example value", EncryptedFile(folder.root, name).read(key))
        entry.write(key, "next example value")
        assertEquals("next example value", entry.read(key))
        draft.writeBytes(byteArrayOf(3))
        entry.delete()
        assertNull(entry.read(key))
        assertFalse(draft.exists())
    }

    @Test
    fun neitherAnotherOriginNorAnotherRecordCanOpenCopiedCiphertext() {
        val original = EncryptedFile(folder.root, name)
        original.write(key, "example value")
        val file = folder.root.listFiles()!!.single()
        for (otherName in listOf("device:https://other.example.com", "notifications")) {
            val other = EncryptedFile(folder.root, otherName)
            other.write(key, "other value")
            val destination = folder.root.listFiles()!!.single { it != file }
            file.copyTo(destination, overwrite = true)
            assertThrows(GeneralSecurityException::class.java) { other.read(key) }
            other.delete()
        }
        assertEquals("example value", original.read(key))
    }

    @Test
    fun corruptedOrTruncatedStateCannotBeMistakenForAnUnpairedDevice() {
        val entry = EncryptedFile(folder.root, name)
        entry.write(key, "example value")
        val file = folder.root.listFiles()!!.single()
        val bytes = file.readBytes()
        bytes[bytes.lastIndex] = bytes.last().inc()
        file.writeBytes(bytes)
        assertThrows(GeneralSecurityException::class.java) { entry.read(key) }
        file.writeBytes(byteArrayOf(1))
        assertThrows(IOException::class.java) { entry.read(key) }
    }
}
