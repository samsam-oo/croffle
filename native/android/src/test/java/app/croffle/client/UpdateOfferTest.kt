package app.croffle.client

import app.croffle.client.UpdateOffer.Action
import com.google.android.play.core.install.model.UpdateAvailability.DEVELOPER_TRIGGERED_UPDATE_IN_PROGRESS
import com.google.android.play.core.install.model.UpdateAvailability.UPDATE_AVAILABLE
import com.google.android.play.core.install.model.UpdateAvailability.UPDATE_NOT_AVAILABLE
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class UpdateOfferTest {
    @Test
    fun foregroundAloneCanOnlyRecoverAnInterruptedUpdate() {
        val offer = UpdateOffer()
        assertNull(offer.decide(UPDATE_AVAILABLE, true))
        assertNull(offer.decide(null, false))
        assertEquals(Action.RESUME, offer.decide(DEVELOPER_TRIGGERED_UPDATE_IN_PROGRESS, true))
        // The engine response on the same cold launch must not stack another prompt.
        offer.request()
        assertNull(offer.decide(UPDATE_AVAILABLE, true))
    }

    @Test
    fun offerSurvivesAnInterruptedCheckButNotCancellationOrLateRecovery() {
        val offer = UpdateOffer()
        offer.request()
        offer.pause()
        assertEquals(Action.START, offer.decide(UPDATE_AVAILABLE, true))
        offer.pause()
        offer.close()
        assertNull(offer.decide(DEVELOPER_TRIGGERED_UPDATE_IN_PROGRESS, true))
        offer.pause()
        assertNull(offer.decide(UPDATE_AVAILABLE, true))
    }

    @Test
    fun onlyAnEngineOfferCanFallBackToTheListingAndOnlyOnce() {
        for (status in listOf(null, UPDATE_NOT_AVAILABLE, UPDATE_AVAILABLE)) {
            val offer = UpdateOffer()
            assertNull(offer.decide(status, false))
            offer.request()
            assertEquals(Action.LISTING, offer.decide(status, false))
            offer.pause()
            assertNull(offer.decide(status, false))
        }
    }
}
