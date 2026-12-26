package app.croffle.client

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class RegistrationProofTest {
    private var timeout: Runnable? = null
    private val inbox = RegistrationProof(
        schedule = { task, _ ->
            assertNull(timeout)
            timeout = task
        },
        remove = { task -> if (timeout === task) timeout = null },
    )
    private val replies = mutableListOf<String?>()
    private val proof = "ab".repeat(32)

    private fun challenge(nonce: String, value: String = proof) =
        mapOf("kind" to "registration", "nonce" to nonce, "proof" to value)

    private fun take() = inbox.take { replies.add(it) }

    @Test
    fun earlyDeliveryKeepsOnlyFirstValidProofAndConsumesItOnce() {
        val nonce = inbox.expect()
        assertTrue(nonce.matches(Regex("[0-9a-f]{64}")))
        inbox.receive(challenge(nonce, "a".repeat(63)))
        inbox.receive(challenge(nonce, proof.uppercase()))
        inbox.receive(challenge(nonce, "g".repeat(64)))
        inbox.receive(challenge(nonce) + ("kind" to "answer_needed"))
        inbox.receive(challenge(nonce))
        inbox.receive(challenge(nonce, "f".repeat(64)))
        take()
        assertNull(timeout)
        inbox.receive(challenge(nonce))
        take()
        assertEquals(listOf(proof, null), replies)
    }

    @Test
    fun waitingAcceptsAnUntaggedChallengeButNotAnotherRequestsProof() {
        val old = inbox.expect()
        take()
        val nonce = inbox.expect()
        take()
        inbox.receive(challenge(old))
        assertEquals(listOf(null), replies)
        inbox.receive(mapOf("nonce" to nonce, "proof" to proof))
        assertEquals(listOf(null, proof), replies)
        assertNull(timeout)
    }

    @Test
    fun timeoutAndDisableRejectOnceAndDiscardLateDeliveries() {
        val expired = inbox.expect()
        take()
        checkNotNull(timeout).run()
        inbox.receive(challenge(expired))
        val disabled = inbox.expect()
        take()
        inbox.cancel()
        inbox.receive(challenge(disabled))
        take()
        assertEquals(listOf(null, null, null), replies)
        assertNull(timeout)
    }

    @Test
    fun abandonedRegistrationCannotSupplyTheNextProof() {
        val nonce = inbox.expect()
        inbox.receive(challenge(nonce))
        checkNotNull(timeout).run()
        take()
        assertEquals(listOf(null), replies)
    }
}
