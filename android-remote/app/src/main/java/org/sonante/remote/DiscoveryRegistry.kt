package org.sonante.remote

internal data class DiscoveredServer(
    val serviceKey: String,
    val advertisedId: String,
    val name: String,
    val endpoint: ServerEndpoint,
    val mode: String? = null,
)

internal object DiscoveryAdvertisementParser {
    private val advertisedIdPattern = Regex("^[0-9a-f]{32}$")

    fun parse(
        serviceKey: String,
        protocol: String?,
        advertisedId: String?,
        advertisedName: String?,
        fallbackName: String,
        addresses: List<String>,
        port: Int,
        advertisedMode: String? = null,
    ): DiscoveredServer? {
        if (protocol != "1" || advertisedId == null || !advertisedIdPattern.matches(advertisedId)) {
            return null
        }
        val address = addresses
            .asSequence()
            .map { it.substringBefore('%') }
            .firstOrNull { ServerEndpoint.isPrivateIpv4(it) }
            ?: return null
        val endpoint = ServerEndpoint.parse(address, port.toString()) ?: return null
        val name = KnownServerCodec.normalizeName(advertisedName.orEmpty())
            ?: KnownServerCodec.normalizeName(fallbackName)
            ?: "Sonante"
        return DiscoveredServer(serviceKey, advertisedId, name, endpoint, equipmentMode(advertisedMode))
    }
}

/** Dedupe by resolved endpoint; the DNS-SD id is an untrusted display attribute. */
internal class DiscoveryRegistry {
    private val services = linkedMapOf<String, DiscoveredServer>()

    fun upsert(server: DiscoveredServer) {
        services[server.serviceKey] = server
    }

    fun remove(serviceKey: String) {
        services.remove(serviceKey)
    }

    fun clear() {
        services.clear()
    }

    fun hasServices(): Boolean = services.isNotEmpty()

    fun detected(endpoint: ServerEndpoint): DiscoveredServer? = services.values.firstOrNull { it.endpoint == endpoint }

    fun containsEndpoint(endpoint: ServerEndpoint): Boolean = detected(endpoint) != null

    fun snapshot(known: Collection<KnownServer>): List<DiscoveredServer> {
        val knownEndpoints = known.mapTo(mutableSetOf()) { it.endpoint }
        return services.values
            .asSequence()
            .filterNot { it.endpoint in knownEndpoints }
            .distinctBy { it.endpoint }
            .sortedWith(compareBy(DiscoveredServer::name, { it.endpoint.authority }))
            .toList()
    }
}

internal enum class DiscoveryOutcome { FOUND, EMPTY, UNAVAILABLE }

internal fun discoveryOutcome(failed: Boolean, hasServices: Boolean): DiscoveryOutcome = when {
    failed -> DiscoveryOutcome.UNAVAILABLE
    hasServices -> DiscoveryOutcome.FOUND
    else -> DiscoveryOutcome.EMPTY
}

/** Lets async DNS-SD resolutions be ignored after a service is lost or replaced. */
internal class ServiceResolutionEpochs {
    private val revisions = mutableMapOf<String, Int>()

    fun next(serviceKey: String): Int = (revisions[serviceKey] ?: 0).plus(1).also {
        revisions[serviceKey] = it
    }

    fun invalidate(serviceKey: String) {
        revisions[serviceKey] = (revisions[serviceKey] ?: 0) + 1
    }

    fun isCurrent(serviceKey: String, revision: Int): Boolean = revisions[serviceKey] == revision

    fun clear() = revisions.clear()
}

internal fun equipmentMode(mode: String?): String? = when (mode) {
    "desktop", "appliance" -> mode
    else -> null
}

internal fun equipmentModeLabel(mode: String?): String? = when (mode) {
    "desktop" -> "Desktop"
    "appliance" -> "Appliance"
    else -> null
}
