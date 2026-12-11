package org.sonante.remote

internal data class ServerEndpoint(val address: String, val port: Int) {
    val origin: String get() = "http://$address:$port"
    val authority: String get() = "$address:$port"

    fun permits(url: android.net.Uri): Boolean =
        url.scheme?.equals("http", ignoreCase = true) == true &&
            url.userInfo == null &&
            url.host?.equals(address, ignoreCase = true) == true &&
            url.port == port

    companion object {
        private fun privateOctets(address: String): List<Int>? {
            val octets = address.split('.')
            if (octets.size != 4) return null
            val values = octets.map { part ->
                if (part.isEmpty() || part.length > 3 || part.any { it !in '0'..'9' }) return null
                if (part.length > 1 && part.startsWith('0')) return null
                part.toIntOrNull()?.takeIf { it in 0..255 } ?: return null
            }

            val a = values[0]
            val b = values[1]
            val privateAddress = a == 10 ||
                (a == 172 && b in 16..31) ||
                (a == 192 && b == 168) ||
                (a == 169 && b == 254)
            return values.takeIf { privateAddress }
        }

        fun isPrivateIpv4(addressInput: String): Boolean =
            privateOctets(addressInput.trim()) != null

        fun parse(addressInput: String, portInput: String): ServerEndpoint? {
            val values = privateOctets(addressInput.trim()) ?: return null

            val port = portInput.trim().toIntOrNull()?.takeIf { it in 1024..65535 } ?: return null
            return ServerEndpoint(values.joinToString("."), port)
        }
    }
}
