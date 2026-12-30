package app.croffle.client

import org.junit.Assert.assertEquals
import org.junit.Test

class TabBackNavigationTest {
    private class Host {
        val reads = mutableListOf<(Boolean) -> Unit>()
        var backgrounds = 0
        var historyBacks = 0
        val navigation = TabBackNavigation(
            readRoot = { reads.add(it) },
            rootBack = { backgrounds++ },
            detailBack = { historyBacks++ },
        )
    }

    @Test
    fun rootBackLeavesTheAppWithoutTraversingChatHistory() {
        val host = Host()
        host.navigation.back()
        host.reads.removeAt(0)(true)
        assertEquals(0, host.historyBacks)
        assertEquals(1, host.backgrounds)
    }

    @Test
    fun detailsAndOverlaysKeepTheExistingBackDispatcher() {
        val host = Host()
        host.navigation.back()
        host.reads.removeAt(0)(false)
        assertEquals(1, host.historyBacks)
        assertEquals(0, host.backgrounds)
        host.navigation.back()
        host.reads.removeAt(0)(true)
        assertEquals(1, host.backgrounds)
    }

    @Test
    fun repeatedBackWhileReadingThePageActsOnlyOnce() {
        val host = Host()
        host.navigation.back()
        host.navigation.back()
        assertEquals(1, host.reads.size)
        val answer = host.reads.removeAt(0)
        answer(true)
        answer(true)
        assertEquals(1, host.backgrounds)
        assertEquals(0, host.historyBacks)
    }

    @Test
    fun pauseOrDestroyCancelsTheReadWithoutCancellingANewHostsBack() {
        val host = Host()
        host.navigation.back()
        val old = host.reads.removeAt(0)
        host.navigation.cancel()
        host.navigation.back()
        old(true)
        assertEquals(0, host.backgrounds)
        assertEquals(0, host.historyBacks)
        host.reads.removeAt(0)(false)
        assertEquals(1, host.historyBacks)

        host.navigation.back()
        val destroyed = host.reads.removeAt(0)
        host.navigation.cancel()
        destroyed(false)
        assertEquals(1, host.historyBacks)
    }
}
