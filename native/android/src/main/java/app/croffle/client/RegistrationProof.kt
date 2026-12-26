package app.croffle.client

import java.security.SecureRandom

/** One registration at a time. Both FCM delivery and Rust calls run here on the main looper. */
internal class RegistrationProof(
    private val schedule: (Runnable, Long) -> Unit,
    private val remove: (Runnable) -> Unit,
) {
    private val random = SecureRandom()
    private val expire = Runnable { cancel() }
    private var nonce: String? = null
    private var earlyProof: String? = null
    private var waiting: ((String?) -> Unit)? = null

    fun expect(): String {
        cancel()
        val next = ByteArray(32).also(random::nextBytes).toHexString()
        nonce = next
        // The gateway request itself can fail, in which case nobody calls take().
        schedule(expire, 45_000)
        return next
    }

    fun receive(data: Map<String, String>) {
        val expected = nonce ?: return
        val proof = data["proof"] ?: return
        if (data["nonce"] != expected || earlyProof != null) return
        if (data["kind"]?.let { it != "registration" } == true) return
        if (proof.length != 64 || !proof.all { it in '0'..'9' || it in 'a'..'f' }) return

        // FCM can beat the gateway's HTTP 202. Keep only the first matching proof.
        if (waiting == null) earlyProof = proof else finish(proof)
    }

    fun take(reply: (String?) -> Unit) {
        if (nonce == null || waiting != null) return reply(null)
        waiting = reply
        if (earlyProof != null) return finish(earlyProof)
        remove(expire)
        schedule(expire, 20_000)
    }

    fun cancel() = finish(null)

    private fun finish(proof: String?) {
        remove(expire)
        nonce = null
        earlyProof = null
        val reply = waiting
        waiting = null
        reply?.invoke(proof)
    }
}
