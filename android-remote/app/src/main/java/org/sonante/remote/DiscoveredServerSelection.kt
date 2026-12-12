package org.sonante.remote

import java.util.UUID

internal data class DiscoveredServerSelection(
    val servers: List<KnownServer>,
    val selected: KnownServer,
)

/** Persist a user-selected discovery result while keeping credentials origin-bound in WebView. */
internal fun selectDiscoveredServer(
    knownServers: List<KnownServer>,
    candidate: DiscoveredServer,
): DiscoveredServerSelection? {
    val endpoint = ServerEndpoint.parse(candidate.endpoint.address, candidate.endpoint.port.toString()) ?: return null
    val discoveredName = KnownServerCodec.normalizeName(candidate.name) ?: return null
    val existing = knownServers.firstOrNull { it.endpoint == endpoint }
        ?: knownServers.firstOrNull { it.advertisedInstanceId == candidate.advertisedId }
    val selected = KnownServer(
        id = existing?.id ?: UUID.randomUUID().toString(),
        name = existing?.name ?: discoveredName,
        endpoint = endpoint,
        advertisedInstanceId = candidate.advertisedId,
        mode = candidate.mode,
    )
    val servers = if (existing == null) knownServers + selected else knownServers.map {
        if (it.id == existing.id) selected else it
    }
    return DiscoveredServerSelection(servers, selected)
}
