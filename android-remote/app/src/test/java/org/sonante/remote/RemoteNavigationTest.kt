package org.sonante.remote

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class RemoteNavigationTest {
    private fun server(id: String, host: Int) =
        KnownServer(id, id, ServerEndpoint.parse("192.168.1.$host", "8787")!!)

    private val sala = server("sala", 10)
    private val quarto = server("quarto", 11)
    private val cozinha = server("cozinha", 12)

    private fun back(fullscreen: Boolean = false, form: Boolean = false, list: Boolean = false, ready: Boolean = true, servers: Boolean = true) =
        backTarget(fullscreen, form, list, ready, servers)

    @Test
    fun backFromTheRemoteAsksThePageAndNeverOpensTheDeviceList() {
        assertEquals(BackTarget.ASK_PAGE, back())
        assertEquals(BackTarget.BACKGROUND, back(ready = false))
        assertEquals(BackTarget.EXIT_FULLSCREEN, back(fullscreen = true))
        assertTrue(pageHandledBack("true"))
        listOf("false", null, "null", "\"true\"").forEach { assertFalse(pageHandledBack(it)) }
    }

    @Test
    fun backFromTheDeviceListReturnsToTheOpenRemote() {
        assertEquals(BackTarget.RETURN_TO_REMOTE, back(list = true))
        assertEquals(BackTarget.BACKGROUND, back(list = true, ready = false))
        assertEquals(BackTarget.SERVER_LIST, back(form = true))
        assertEquals(BackTarget.BACKGROUND, back(form = true, ready = false, servers = false))
    }

    @Test
    fun theCurrentDeviceComesFirstAndTheOthersKeepTheirOrder() {
        val saved = listOf(sala, quarto, cozinha)
        assertEquals(listOf(cozinha, sala, quarto), currentServerFirst(saved, "cozinha"))
        assertEquals(saved, currentServerFirst(saved, null))
    }

    @Test
    fun onlyAnotherDeviceStartsAConnection() {
        assertTrue(returnsToOpenRemote(sala, "sala", sala.endpoint, remoteReady = true))
        assertFalse(returnsToOpenRemote(quarto, "sala", sala.endpoint, remoteReady = true))
        assertFalse(returnsToOpenRemote(sala, "sala", sala.endpoint, remoteReady = false))
        assertFalse("an edited address is another place", returnsToOpenRemote(sala, "sala", quarto.endpoint, remoteReady = true))
    }

    @Test
    fun connectedIsShownOnlyWhileThePageReceivesTheState() {
        assertEquals(CurrentServerState.CONNECTED, currentServerState("\"connected\"", hasNetwork = true))
        assertEquals(CurrentServerState.LOST, currentServerState("\"connected\"", hasNetwork = false))
        assertEquals(CurrentServerState.RECONNECTING, currentServerState("\"reconnecting\"", hasNetwork = true))
        assertEquals(CurrentServerState.PAIRING, currentServerState("\"pairing\"", hasNetwork = true))
        listOf("\"disconnected\"", "\"\"", "null", null).forEach {
            assertEquals(CurrentServerState.LOST, currentServerState(it, hasNetwork = true))
        }
    }

    @Test
    fun aPageThatDrewNothingIsRecognized() {
        listOf("\"pairing\"", "\"connected\"", "\"disconnected\"").forEach { assertTrue(pageHasContent(it)) }
        listOf("\"\"", "null", null).forEach { assertFalse(pageHasContent(it)) }
    }

    @Test
    fun theAppOpensTheLastDeviceUsed() {
        val saved = listOf(sala, quarto)
        assertEquals(quarto, startupServer(saved, "quarto"))
        assertEquals(sala, startupServer(listOf(sala), null))
        assertNull("updated from 0.1.0 with several devices and no record yet", startupServer(saved, null))
        assertNull("the last one was removed", startupServer(saved, "cozinha"))
        assertNull(startupServer(emptyList(), "sala"))
    }
}
