package org.sonante.remote

internal object RemoteWebFailurePolicy {
    fun shouldShowUnavailable(isForMainFrame: Boolean): Boolean = isForMainFrame

    fun diagnosticCategory(path: String): String = when {
        path == "/" -> "document"
        path == "/api/v1/state" -> "state"
        path.contains("artwork") -> "artwork"
        path.startsWith("/api/v1/library/") -> "library"
        path.startsWith("/api/v1/") -> "api"
        else -> "asset"
    }
}
