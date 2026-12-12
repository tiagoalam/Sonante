package org.sonante.remote

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.util.UUID

class KnownServerCodecTest {
    @Test
    fun roundTripsMultipleServersAndLocalizedNames() {
        val servers = listOf(
            KnownServer(UUID.randomUUID().toString(), "Sala | principal", ServerEndpoint("192.168.1.20", 8787)),
            KnownServer(UUID.randomUUID().toString(), "Quarto – música", ServerEndpoint("10.0.0.8", 9000)),
        )

        assertEquals(servers, KnownServerCodec.decode(KnownServerCodec.encode(servers)))
    }

    @Test
    fun ignoresMalformedRecordsAndRejectsBlankNames() {
        val id = UUID.randomUUID().toString()
        val encoded = KnownServerCodec.encode(
            listOf(KnownServer(id, "  Sonante\nDesktop  ", ServerEndpoint("192.168.1.20", 8787))),
        )
        assertEquals("SonanteDesktop", KnownServerCodec.decode(encoded).single().name)
        assertNull(KnownServerCodec.normalizeName(" \n\t "))
        assertEquals(emptyList<KnownServer>(), KnownServerCodec.decode("invalid"))
    }

    @Test
    fun readsLegacyRecordsAndPersistsUntrustedDiscoveryHintSeparately() {
        val id = UUID.randomUUID().toString()
        val legacy = "sonante-servers-v1\n$id|RGVza3RvcA|192.168.1.20|8787"
        assertEquals(null, KnownServerCodec.decode(legacy).single().advertisedInstanceId)

        val server = KnownServer(
            id,
            "Desktop",
            ServerEndpoint("192.168.1.20", 8787),
            "0123456789abcdef0123456789abcdef",
            "appliance",
        )
        assertEquals(server, KnownServerCodec.decode(KnownServerCodec.encode(listOf(server))).single())
    }
}
