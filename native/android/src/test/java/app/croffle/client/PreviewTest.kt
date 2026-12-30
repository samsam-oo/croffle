package app.croffle.client

import java.io.File
import java.util.Base64
import javax.crypto.Cipher
import javax.crypto.spec.SecretKeySpec
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PreviewTest {
    private val origin = "https://engine.example.com"
    private val binding = "b".repeat(32)
    private val id = "a".repeat(64)
    private val key = ByteArray(32) { it.toByte() }
    private val fixture by lazy {
        // Gradle runs unit tests in native/gen/android/app. Use the same
        // Node fixture as the engine and Apple tests, not a local copy.
        File("../../../../engine/tests/notification_v1.txt").readText().trimEnd()
    }

    private fun message(value: String, kind: String = "reply_finished", identifier: String = id) =
        Notice.parse(mapOf("kind" to kind, "id" to identifier, "sealed" to value,
            "session_id" to "1", "binding" to "c".repeat(32), "title" to "Untrusted", "body" to "Untrusted"))!!

    @Test
    fun sharedEngineEnvelopeIgnoresPlaintextFieldsAndPreservesLargeSession() {
        val alert = message(fixture).open(binding, key.toHexString())!!
        assertEquals("9007199254740993", alert.session)
        assertTrue(alert.reply)
        assertEquals("Sample", alert.title)
        assertEquals("Hello, 세계!", alert.body)
    }

    @Test
    fun wrongKeyPairingKindOrIdCannotRevealTextOrRoute() {
        assertNull(message(fixture).open(binding, "1".repeat(64)))
        assertNull(message(fixture).open("c".repeat(32), key.toHexString()))
        assertNull(message(fixture, "answer_needed").open(binding, key.toHexString()))
        assertNull(message(fixture, identifier = "c".repeat(64)).open(binding, key.toHexString()))
    }

    @Test
    fun rejectChangedNonceCiphertextTagAndNoncanonicalEncoding() {
        for (offset in listOf(3, 40, 2080)) {
            val changed = fixture.replaceRange(offset, offset + 1, if (fixture[offset] == 'A') "B" else "A")
            assertNull(message(changed).open(binding, key.toHexString()))
        }
        val alias = fixture.dropLast(1) + (fixture.last() + 1)
        for (bad in listOf(alias, fixture.dropLast(1), fixture.replaceFirst("v1.", "v2."),
                fixture.replaceRange(3, 4, "+"))) {
            assertNull(message(bad).open(binding, key.toHexString()))
        }
    }

    @Test
    fun onlyValidAlertKindsAndIdsMaySelectGenericText() {
        val fields = mapOf("kind" to "answer_needed", "id" to id, "session_id" to "7", "title" to "Untrusted")
        val generic = Notice.parse(fields)!!
        assertEquals(R.string.croffle_answer_needed, generic.genericBody)
        assertNull(generic.open(binding, key.toHexString()))
        assertNull(Notice.parse(fields + ("kind" to "registration")))
        assertNull(Notice.parse(fields + ("id" to id.uppercase())))
    }

    private fun open(vararg fields: Pair<String, Any>): Notice.Alert? {
        val json = JSONObject().put("kind", "answer_needed").put("binding", binding).put("session_id", "7")
        for ((name, value) in fields) json.put(name, value)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, SecretKeySpec(key, "AES"))
        cipher.updateAAD("croffle.notification.v1:answer_needed:$id".toByteArray())
        val body = ByteArray(1536) { 32 }
        json.toString().toByteArray().copyInto(body)
        val encrypted = cipher.iv + cipher.doFinal(body)
        val value = "v1." + Base64.getUrlEncoder().withoutPadding().encodeToString(encrypted)
        return message(value, "answer_needed").open(binding, key.toHexString())
    }

    @Test
    fun authenticatedRoutesOnlyUseCanonicalIdsAndReserveZeroForChannelApprovals() {
        assertEquals("7", open()!!.session)
        assertFalse(open()!!.reply)
        assertFalse(open("approval" to true, "session_id" to "0")!!.reply)
        assertNull(open()!!.title)
        assertEquals("0", open("session_id" to "0", "approval" to true)!!.session)
        assertEquals("0", open("session_id" to "0")!!.session)
        for (session in listOf("01", "-1", "+7", "9223372036854775808", "../7", "https://example.com")) {
            assertNull(open("session_id" to session))
        }
        assertNull(open("session_id" to 7))
        assertNull(open("session_id" to "0", "approval" to "true"))
        assertNull(open("kind" to "reply_finished"))
        assertNull(open("scheduled" to true))
        val question = JSONObject().put("mode", "text").put("request_id", "1".repeat(32))
        assertNull(open("approval" to true, "question" to question))
        assertNull(open("session_id" to "0", "question" to question))
    }

    @Test
    fun inboxIsReviewOnlyAndItsTapRetainsThePairing() {
        val inbox = "session_id" to "inbox"
        val alert = open(inbox, "title" to "Inbox", "body" to "Review a request.")!!
        assertEquals("Review a request.", alert.body)
        assertFalse(alert.reply)
        val preview = Preview.create(origin, binding)
        val ticket = preview.issue(alert.session)
        val target = Preview.restore(preview.encode()).consume(ticket)!!
        assertEquals("inbox", target.getString("session_id"))
        assertEquals(binding, target.getString("binding"))
        assertNull(open(inbox, "binding" to "c".repeat(32)))
        assertNull(open(inbox, "approval" to true))
        assertNull(open(inbox, "scheduled" to true))
        assertNull(open(inbox, "question" to JSONObject().put("mode", "text").put("request_id", binding)))
    }

    @Test
    fun rejectHalfPreviewsOversizedAndInvisibleTextAsAUnit() {
        val full = "\uD834\uDD1E".repeat(120)
        assertEquals(full, open("title" to "Title", "body" to full)!!.body)
        assertNull(open("title" to "Title"))
        assertNull(open("title" to "A".repeat(97), "body" to "Hello"))
        for (bad in listOf(full + "X", "left\u202eright", "hidden\u034f", "a\nb", " ")) {
            assertNull(open("title" to "Title", "body" to bad))
        }
    }

    @Test
    fun tapsSurviveColdStartButNotConsumptionOrPairingChange() {
        val first = Preview.create(origin, binding)
        val ticket = first.issue("9007199254740993")
        val restored = Preview.restore(first.encode())
        assertTrue(restored.matches(origin, binding))
        assertFalse(restored.matches("https://other.example.com", binding))
        assertFalse(restored.matches(origin, "f".repeat(32)))
        assertEquals(first.key, restored.key)
        assertNull(restored.consume("forged"))
        val target = restored.consume(ticket)!!
        assertEquals(binding, target.getString("binding"))
        assertEquals("9007199254740993", target.getString("session_id"))
        assertNull(Preview.restore(restored.encode()).consume(ticket))
        val fresh = Preview.create(origin, binding)
        assertNotEquals(first.key, fresh.key)
        assertNull(fresh.consume(ticket))
    }

    @Test
    fun redeliveryDoesNotCountAgainEvenAfterTheTapAndProcessDeath() {
        val preview = Preview.create(origin, binding)
        assertTrue(preview.remember(id))
        val ticket = preview.issue("7")
        val restarted = Preview.restore(preview.encode())
        assertFalse(restarted.remember(id))
        assertEquals("7", restarted.consume(ticket)!!.getString("session_id"))
        val reopened = Preview.restore(restarted.encode())
        assertFalse(reopened.remember(id))
        assertTrue(reopened.remember("c".repeat(64)))
        assertTrue(Preview.create(origin, "c".repeat(32)).remember(id))
    }

    @Test
    fun staleTicketsAreBoundedWithoutDisplacingTheMostRecentTap() {
        val preview = Preview.create(origin, binding)
        val oldest = preview.issue("1")
        repeat(100) { preview.issue("2") }
        val newest = preview.issue("3")
        assertNull(preview.consume(oldest))
        assertEquals("3", preview.consume(newest)!!.getString("session_id"))
    }

    @Test
    fun onlyActiveUnexpiredFcmRegistrationsCanNotify() {
        val now = 1_900_000_000L
        val lifetime = 90L * 24 * 60 * 60
        val push = JSONObject().put("platform", "fcm").put("environment", "production")
        val active = JSONObject().put("confirmed_at", now).put("push", push)
            .put("send_token", "s1." + "x".repeat(64))
        val record = JSONObject().put("engine", origin).put("active", active).put("binding", binding)
        assertEquals(binding, Registration.active(record.toString(), now)!!.binding)
        assertNotNull(Registration.active(record.toString(), now + lifetime - 1))
        assertNull(Registration.active(record.toString(), now + lifetime))
        assertNull(Registration.active(record.toString(), now - 1))
        push.put("platform", "apns")
        assertNull(Registration.active(record.toString(), now))
        push.put("platform", "fcm")
        active.put("send_token", "retired")
        assertNull(Registration.active(record.toString(), now))
        record.put("active", JSONObject.NULL)
        assertNull(Registration.active(record.toString(), now))
    }
}
