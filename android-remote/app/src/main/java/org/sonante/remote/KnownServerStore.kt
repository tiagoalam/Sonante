package org.sonante.remote

import android.content.SharedPreferences
import java.nio.charset.StandardCharsets
import java.util.UUID
import java.util.Base64

internal data class KnownServer(
    val id: String,
    val name: String,
    val endpoint: ServerEndpoint,
    /** Untrusted DNS-SD hint, used to match a saved entry after the user selects a result. */
    val advertisedInstanceId: String? = null,
    val mode: String? = null,
)

internal object KnownServerCodec {
    private const val HEADER = "sonante-servers-v1"
    private val ADVERTISED_ID = Regex("^[0-9a-f]{32}$")

    fun encode(servers: List<KnownServer>): String = buildString {
        append(HEADER)
        servers.forEach { server ->
            val safeName = normalizeName(server.name) ?: return@forEach
            append('\n')
            append(server.id)
            append('|')
            append(Base64.getUrlEncoder().withoutPadding().encodeToString(safeName.toByteArray(StandardCharsets.UTF_8)))
            append('|')
            append(server.endpoint.address)
            append('|')
            append(server.endpoint.port)
            server.advertisedInstanceId
                ?.takeIf { ADVERTISED_ID.matches(it) }
                ?.let {
                    append('|')
                    append(it)
                }
            if (equipmentMode(server.mode) != null) {
                if (server.advertisedInstanceId?.let(ADVERTISED_ID::matches) != true) append('|')
                append('|')
                append(server.mode)
            }
        }
    }

    fun decode(serialized: String): List<KnownServer> {
        val lines = serialized.lineSequence().iterator()
        if (!lines.hasNext() || lines.next() != HEADER) return emptyList()
        val servers = mutableListOf<KnownServer>()
        val seen = mutableSetOf<String>()
        while (lines.hasNext()) {
            val fields = lines.next().split('|')
            if (fields.size !in 4..6) continue
            val id = runCatching { UUID.fromString(fields[0]).toString() }.getOrNull() ?: continue
            if (!seen.add(id)) continue
            val name = runCatching {
                String(Base64.getUrlDecoder().decode(fields[1]), StandardCharsets.UTF_8)
            }.getOrNull()?.let(::normalizeName) ?: continue
            val endpoint = ServerEndpoint.parse(fields[2], fields[3]) ?: continue
            val advertisedId = fields.getOrNull(4)?.takeIf { ADVERTISED_ID.matches(it) }
            servers += KnownServer(id, name, endpoint, advertisedId, equipmentMode(fields.getOrNull(5)))
        }
        return servers
    }

    fun normalizeName(value: String): String? {
        val normalized = value.trim().filterNot(Char::isISOControl).take(48)
        return normalized.takeIf { it.isNotBlank() }
    }
}

internal class KnownServerStore(private val preferences: SharedPreferences) {
    fun read(): List<KnownServer> {
        if (preferences.contains(KEY_SERVERS)) {
            return KnownServerCodec.decode(preferences.getString(KEY_SERVERS, "").orEmpty())
        }

        val legacyAddress = preferences.getString(KEY_LEGACY_ADDRESS, "").orEmpty()
        val legacyPort = preferences.getString(KEY_LEGACY_PORT, DEFAULT_PORT).orEmpty()
        val endpoint = ServerEndpoint.parse(legacyAddress, legacyPort) ?: return emptyList()
        val migrated = listOf(KnownServer(UUID.randomUUID().toString(), "Sonante", endpoint))
        write(migrated)
        return migrated
    }

    fun write(servers: List<KnownServer>) {
        preferences.edit().putString(KEY_SERVERS, KnownServerCodec.encode(servers)).apply()
    }

    companion object {
        private const val KEY_SERVERS = "known_servers_v1"
        private const val KEY_LEGACY_ADDRESS = "last_server_address"
        private const val KEY_LEGACY_PORT = "last_server_port"
        private const val DEFAULT_PORT = "8787"
    }
}
