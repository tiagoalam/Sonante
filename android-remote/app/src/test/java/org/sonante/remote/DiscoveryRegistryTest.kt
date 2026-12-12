package org.sonante.remote

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.util.UUID

class DiscoveryRegistryTest {
    @Test
    fun completionStatusReflectsFoundEmptyAndUnavailableOutcomes() {
        assertEquals(DiscoveryOutcome.FOUND, discoveryOutcome(failed = false, hasServices = true))
        assertEquals(DiscoveryOutcome.EMPTY, discoveryOutcome(failed = false, hasServices = false))
        assertEquals(DiscoveryOutcome.UNAVAILABLE, discoveryOutcome(failed = true, hasServices = true))
    }

    @Test
    fun parsesOnlySupportedAdvertisementsWithPrivateIpv4() {
        val parsed = DiscoveryAdvertisementParser.parse(
            serviceKey = "_sonante._tcp.local.|Sonante Remote abc123",
            protocol = "1",
            advertisedId = "0123456789abcdef0123456789abcdef",
            advertisedName = "Living room",
            advertisedMode = "appliance",
            fallbackName = "Sonante Remote abc123",
            addresses = listOf("fe80::1", "192.168.1.20"),
            port = 8787,
        )

        assertEquals("Living room", parsed?.name)
        assertEquals("Appliance", equipmentModeLabel(parsed?.mode))
        assertNull(equipmentMode("unknown"))
        assertEquals(ServerEndpoint("192.168.1.20", 8787), parsed?.endpoint)
    }

    @Test
    fun rejectsUnknownProtocolMalformedIdentityAndPublicAddresses() {
        assertNull(
            DiscoveryAdvertisementParser.parse(
            serviceKey = "service",
            protocol = "2",
            advertisedId = "0123456789abcdef0123456789abcdef",
            advertisedName = "Desktop",
            fallbackName = "Sonante",
            addresses = listOf("203.0.113.4"),
            port = 8787,
            ),
        )
        assertNull(
            DiscoveryAdvertisementParser.parse(
            serviceKey = "service",
            protocol = "1",
            advertisedId = "untrusted",
            advertisedName = "Desktop",
            fallbackName = "Sonante",
            addresses = listOf("192.168.1.20"),
            port = 8787,
            ),
        )
        assertNull(
            DiscoveryAdvertisementParser.parse(
            serviceKey = "service",
            protocol = "1",
            advertisedId = "0123456789abcdef0123456789abcdef",
            advertisedName = "Desktop",
            fallbackName = "Sonante",
            addresses = listOf("203.0.113.4"),
            port = 8787,
            ),
        )
    }

    @Test
    fun duplicateServiceRecordsAndKnownEndpointsAreHidden() {
        val known = KnownServer(UUID.randomUUID().toString(), "Desktop", ServerEndpoint("192.168.1.20", 8787))
        val registry = DiscoveryRegistry()
        registry.upsert(DiscoveredServer("service-a", "a".repeat(32), "First", known.endpoint))
        registry.upsert(DiscoveredServer("service-b", "b".repeat(32), "Duplicate", known.endpoint))
        registry.upsert(DiscoveredServer("service-c", "c".repeat(32), "Second", ServerEndpoint("192.168.1.21", 8787)))

        assertEquals(listOf("192.168.1.21:8787"), registry.snapshot(listOf(known)).map { it.endpoint.authority })
    }

    @Test
    fun aClaimedInstanceIdDoesNotMergeDifferentAddressesAndLostServicesAreRemoved() {
        val registry = DiscoveryRegistry()
        registry.upsert(DiscoveredServer("service-a", "d".repeat(32), "Living room", ServerEndpoint("192.168.1.20", 8787)))
        registry.upsert(DiscoveredServer("service-b", "d".repeat(32), "Living room", ServerEndpoint("192.168.1.22", 8787)))

        assertEquals(2, registry.snapshot(emptyList()).size)
        registry.remove("service-a")
        assertEquals(listOf("192.168.1.22:8787"), registry.snapshot(emptyList()).map { it.endpoint.authority })
    }

    @Test
    fun lostOrReplacedServiceInvalidatesItsOutstandingResolution() {
        val epochs = ServiceResolutionEpochs()
        val stale = epochs.next("service")
        epochs.invalidate("service")
        val current = epochs.next("service")

        assertEquals(false, epochs.isCurrent("service", stale))
        assertEquals(true, epochs.isCurrent("service", current))
    }
}
