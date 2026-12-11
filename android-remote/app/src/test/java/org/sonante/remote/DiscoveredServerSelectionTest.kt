package org.sonante.remote

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Test

class DiscoveredServerSelectionTest {
    @Test
    fun selectingChangedAddressUpdatesTheChosenServerAndUsesItsNormalOrigin() {
        val old = KnownServer(
            id = "saved-server",
            name = "Living room",
            endpoint = ServerEndpoint.parse("192.168.10.10", "8788")!!,
            advertisedInstanceId = "0123456789abcdef0123456789abcdef",
        )
        val candidate = DiscoveredServer(
            serviceKey = "sonante-service",
            advertisedId = old.advertisedInstanceId!!,
            name = "Sonante Desktop",
            endpoint = ServerEndpoint.parse("192.168.10.222", "8788")!!,
        )

        val selection = selectDiscoveredServer(listOf(old), candidate)

        assertNotNull(selection)
        assertEquals(listOf("saved-server"), selection!!.servers.map(KnownServer::id))
        assertEquals("Living room", selection.selected.name)
        assertEquals(candidate.endpoint, selection.selected.endpoint)
        assertEquals("http://192.168.10.222:8788", selection.selected.endpoint.origin)
    }

    @Test
    fun selectingAnAlreadySavedEndpointReusesThatEntry() {
        val saved = KnownServer("saved", "Tablet room", ServerEndpoint.parse("192.168.10.222", "8788")!!)
        val candidate = DiscoveredServer(
            "service", "0123456789abcdef0123456789abcdef", "Discovered name", saved.endpoint,
        )

        val selection = selectDiscoveredServer(listOf(saved), candidate)

        assertNotNull(selection)
        assertEquals(1, selection!!.servers.size)
        assertEquals("saved", selection.selected.id)
        assertEquals("Tablet room", selection.selected.name)
        assertSame(selection.selected, selection.servers.single())
    }

    @Test
    fun invalidPrivateEndpointCannotBeSelected() {
        val candidate = DiscoveredServer(
            "service", "0123456789abcdef0123456789abcdef", "Sonante",
            ServerEndpoint("8.8.8.8", 8788),
        )

        assertNull(selectDiscoveredServer(emptyList(), candidate))
    }
}
