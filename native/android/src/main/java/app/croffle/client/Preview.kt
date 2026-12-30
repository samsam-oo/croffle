package app.croffle.client

import java.nio.charset.CharacterCodingException
import java.security.GeneralSecurityException
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec
import kotlin.io.encoding.Base64
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

private val bindingFormat = Regex("[0-9a-f]{32}")
private val idFormat = Regex("[0-9a-f]{64}")

/** Just the fields needed from the native notification registration. Do not
 * keep the FCM, send or revoke tokens in the notification or the tap queue. */
internal class Registration private constructor(val origin: String, val binding: String?) {
    companion object {
        private const val LIFETIME = 90L * 24 * 60 * 60
        private val sendToken = Regex("s1\\.[a-zA-Z0-9_-]{64,6144}")

        fun active(text: String, now: Long): Registration? {
            val record = try {
                JSONObject(text)
            } catch (_: JSONException) {
                return null
            }
            val origin = record.opt("engine") as? String ?: return null
            val active = record.optJSONObject("active") ?: return null
            val push = active.optJSONObject("push") ?: return null
            if (push.opt("platform") != "fcm" || push.opt("environment") != "production") return null
            val confirmed = when (val value = active.opt("confirmed_at")) {
                is Long -> value
                is Int -> value.toLong()
                else -> return null
            }
            // Same acceptance window and token format as Registration::age in Rust.
            if (confirmed !in 0..now || now - confirmed >= LIFETIME) return null
            val token = active.opt("send_token") as? String ?: return null
            if (!sendToken.matches(token) || origin.isEmpty()) return null
            return Registration(origin, record.opt("binding") as? String)
        }
    }
}

/** One encrypted preview record. Android may kill the process between posting
 * and tapping: keep only one-use routes, never the chat text. Clearing or
 * replacing this key invalidates every outstanding ticket at once. */
internal class Preview private constructor(private val record: JSONObject) {
    val key: String = record.getString("key")
    val binding: String = record.getString("binding")
    private val tickets = record.getJSONArray("tickets")

    fun matches(origin: String, binding: String?): Boolean =
        this.binding == binding && record.getString("origin") == origin

    fun encode(): String = record.toString()

    /** Redelivery must neither count twice nor invalidate the first tap.
     * Only commit this draft together with an authenticated alert's ticket. */
    fun remember(id: String): Boolean {
        val recent = record.optJSONArray("received") ?: JSONArray().also { record.put("received", it) }
        for (i in 0 until recent.length()) if (recent.getString(i) == id) return false
        if (recent.length() >= MAX_TICKETS) recent.remove(0)
        recent.put(id)
        return true
    }

    fun issue(session: String): String {
        val ticket = randomHex(16)
        if (tickets.length() >= MAX_TICKETS) tickets.remove(0)
        tickets.put(JSONObject().put("ticket", ticket).put("session_id", session))
        return ticket
    }

    fun consume(ticket: String): JSONObject? {
        for (i in 0 until tickets.length()) {
            val entry = tickets.getJSONObject(i)
            if (entry.getString("ticket") == ticket) {
                tickets.remove(i)
                return JSONObject().put("session_id", entry.getString("session_id")).put("binding", binding)
            }
        }
        return null
    }

    companion object {
        private const val MAX_TICKETS = 50
        private val random = SecureRandom()
        private fun randomHex(size: Int) = ByteArray(size).also(random::nextBytes).toHexString()

        fun create(origin: String, binding: String): Preview {
            require(origin.isNotEmpty() && bindingFormat.matches(binding))
            return Preview(JSONObject().put("origin", origin).put("binding", binding)
                .put("key", randomHex(32)).put("tickets", JSONArray()))
        }

        fun restore(text: String): Preview = Preview(JSONObject(text))
    }
}

/** The outer envelope selects fixed wording only. Even a plaintext copy of
 * session_id, binding, title or body has no effect on the alert or its tap. */
internal class Notice private constructor(val id: String, private val kind: String, private val sealed: String?) {
    val genericBody: Int
        get() = if (kind == "answer_needed") R.string.croffle_answer_needed else R.string.croffle_reply_finished

    class Alert(val session: String, val title: String?, val body: String?, val reply: Boolean)

    fun open(binding: String, key: String): Alert? {
        val value = sealed ?: return null
        if (value.length != 2089 || !value.startsWith("v1.") || value.last() !in "AQgw") return null
        if (!bindingFormat.matches(binding) || !idFormat.matches(key)) return null
        // 12-byte nonce || 1536-byte space-padded UTF-8 JSON || 16-byte tag.
        val alert = try {
            val bytes = base64.decode(value, 3)
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, SecretKeySpec(key.hexToByteArray(), "AES"),
                GCMParameterSpec(128, bytes, 0, 12))
            cipher.updateAAD("croffle.notification.v1:$kind:$id".toByteArray())
            val plain = cipher.doFinal(bytes, 12, bytes.size - 12)
            JSONObject(plain.decodeToString(throwOnInvalidSequence = true))
        } catch (_: GeneralSecurityException) {
            return null
        } catch (_: IllegalArgumentException) {
            return null
        } catch (_: CharacterCodingException) {
            return null
        } catch (_: JSONException) {
            return null
        }
        if (alert.opt("kind") != kind || alert.opt("binding") != binding) return null
        val session = alert.opt("session_id") as? String ?: return null
        val approval = alert.opt("approval") ?: false
        val scheduled = alert.opt("scheduled") ?: false
        if (approval !is Boolean || scheduled !is Boolean) return null
        if (session == "inbox") {
            if (kind != "answer_needed" || approval || !alert.isNull("question")) return null
        } else {
            val number = session.toLongOrNull() ?: return null
            if (number < 0 || number.toString() != session) return null
            // What a hidden channel chat waits for is only reviewed in the app.
            if (number == 0L && (kind != "answer_needed" || !alert.isNull("question"))) return null
        }
        if (approval && kind != "answer_needed" || scheduled && kind != "reply_finished") return null
        if (!alert.isNull("question")) {
            if (kind != "answer_needed" || approval) return null
            val question = alert.optJSONObject("question") ?: return null
            val request = question.opt("request_id") as? String ?: return null
            if (!bindingFormat.matches(request) || question.opt("mode") !is String) return null
        }
        // Older envelopes authenticated a destination without any text.
        val reply = kind == "reply_finished"
        if (alert.isNull("title") && alert.isNull("body")) return Alert(session, null, null, reply)
        val title = alert.opt("title") as? String ?: return null
        val body = alert.opt("body") as? String ?: return null
        if (!visible(title, 96) || !visible(body, 120)) return null
        return Alert(session, title, body, reply)
    }

    companion object {
        private val base64 = Base64.UrlSafe.withPadding(Base64.PaddingOption.ABSENT)

        fun parse(data: Map<String, String>): Notice? {
            val kind = data["kind"] ?: return null
            if (kind != "reply_finished" && kind != "answer_needed") return null
            val id = data["id"] ?: return null
            if (!idFormat.matches(id)) return null
            return Notice(id, kind, data["sealed"])
        }

        // Count Unicode scalars, not UTF-16 units. As on Apple, reject control,
        // format, line/paragraph separators and other default-ignorable scalars.
        private fun visible(text: String, limit: Int): Boolean {
            if (text.isBlank() || text.codePointCount(0, text.length) > limit) return false
            var i = 0
            while (i < text.length) {
                val c = text.codePointAt(i)
                when (Character.getType(c)) {
                    Character.CONTROL.toInt(), Character.FORMAT.toInt(), Character.SURROGATE.toInt(),
                    Character.LINE_SEPARATOR.toInt(), Character.PARAGRAPH_SEPARATOR.toInt() -> return false
                }
                when (c) {
                    0x034f, in 0x115f..0x1160, in 0x17b4..0x17b5, in 0x180b..0x180f,
                    in 0x2060..0x206f, 0x3164, in 0xfe00..0xfe0f, 0xffa0,
                    in 0xfff0..0xfff8, in 0xe0000..0xe0fff -> return false
                }
                i += Character.charCount(c)
            }
            return true
        }
    }
}
