package org.sonante.remote

import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Test

class RemoteActivityRestoreTest {
    private val server = KnownServer(
        id = "server-one",
        name = "Fixture server",
        endpoint = ServerEndpoint.parse("192.168.1.20", "8787")!!,
    )

    @Test
    fun recreationRestoresOnlyThePreviouslyActiveSavedServer() {
        assertSame(server, restorationTarget(true, server.id, listOf(server)))
        assertNull(restorationTarget(false, server.id, listOf(server)))
        assertNull(restorationTarget(true, null, listOf(server)))
    }

    @Test
    fun removedOrUnknownServerReturnsToTheConnectionScreen() {
        assertNull(restorationTarget(true, server.id, emptyList()))
        assertNull(restorationTarget(true, "unknown", listOf(server)))
    }
}
