package org.sonante.remote

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ServerEndpointTest {
    @Test
    fun acceptsPrivateAndLinkLocalIpv4WithUnprivilegedPorts() {
        assertEquals(ServerEndpoint("10.0.0.8", 8787), ServerEndpoint.parse("10.0.0.8", "8787"))
        assertEquals(ServerEndpoint("172.31.255.1", 1024), ServerEndpoint.parse("172.31.255.1", "1024"))
        assertEquals(ServerEndpoint("192.168.1.20", 65535), ServerEndpoint.parse("192.168.1.20", "65535"))
        assertEquals(ServerEndpoint("169.254.1.2", 8787), ServerEndpoint.parse(" 169.254.1.2 ", "8787"))
    }

    @Test
    fun rejectsNonPrivateMalformedAndAmbiguousAddresses() {
        listOf("8.8.8.8", "172.32.0.1", "192.169.1.1", "127.0.0.1", "0.0.0.0", "192.168.001.1", "192.168.1", "192.168.1.256", "host.local")
            .forEach { assertNull(it, ServerEndpoint.parse(it, "8787")) }
    }

    @Test
    fun rejectsInvalidOrPrivilegedPorts() {
        listOf("0", "80", "1023", "65536", "abc", "").forEach {
            assertNull(it, ServerEndpoint.parse("192.168.1.20", it))
        }
    }
}
