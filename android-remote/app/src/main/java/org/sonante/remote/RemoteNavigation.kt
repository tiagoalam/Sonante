package org.sonante.remote

internal enum class BackTarget { EXIT_FULLSCREEN, SERVER_LIST, RETURN_TO_REMOTE, ASK_PAGE, BACKGROUND }

/** Back never opens the device list from the Remote, and never disconnects. */
internal fun backTarget(
    fullscreen: Boolean,
    formOpen: Boolean,
    listOpen: Boolean,
    remoteReady: Boolean,
    hasServers: Boolean,
): BackTarget = when {
    fullscreen -> BackTarget.EXIT_FULLSCREEN
    formOpen -> if (hasServers) BackTarget.SERVER_LIST else BackTarget.BACKGROUND
    listOpen -> if (remoteReady) BackTarget.RETURN_TO_REMOTE else BackTarget.BACKGROUND
    remoteReady -> BackTarget.ASK_PAGE
    else -> BackTarget.BACKGROUND
}

/**
 * Asks the page to go back. It answers `true` while there was something to go back to.
 * If a page ever answers `false` outside Home, Home (the first button of the bottom bar) opens before the app leaves.
 */
internal const val PAGE_BACK_SCRIPT = "(function(){" +
    "if(window.__sonanteRemoteHandleBack?.()===true)return true;" +
    "var h=document.querySelector('.bottom-nav button');" +
    "if(!h||h.getAttribute('aria-current')==='page')return false;" +
    "h.click();return true})()"

/** Any other answer means that the page is on its Home, or cannot answer. */
internal fun pageHandledBack(evaluationResult: String?): Boolean = evaluationResult == "true"

internal enum class CurrentServerState { CONNECTED, RECONNECTING, LOST, PAIRING }

/** Reads what the page itself shows. These class names exist in Sonante 0.9.0 and later. */
internal const val PAGE_STATE_SCRIPT = "(function(){" +
    "var i=document.querySelector('.connection-indicator');" +
    "if(!i)return document.querySelector('.pair-card')?'pairing':'';" +
    "return ['connected','connecting','reconnecting'].find(function(s){return i.classList.contains(s)})||'disconnected'})()"

/** False when the page drew neither the Remote nor the pairing screen. */
internal fun pageHasContent(evaluationResult: String?): Boolean =
    !evaluationResult?.removeSurrounding("\"").isNullOrEmpty() && evaluationResult != "null"

/** "Connected" needs a network and a page that is receiving the state of Sonante right now. */
internal fun currentServerState(evaluationResult: String?, hasNetwork: Boolean): CurrentServerState = when {
    !hasNetwork -> CurrentServerState.LOST
    else -> when (evaluationResult?.removeSurrounding("\"")) {
        "connected" -> CurrentServerState.CONNECTED
        "connecting", "reconnecting" -> CurrentServerState.RECONNECTING
        "pairing" -> CurrentServerState.PAIRING
        else -> CurrentServerState.LOST
    }
}

internal fun currentServerFirst(servers: List<KnownServer>, currentId: String?): List<KnownServer> =
    servers.sortedByDescending { it.id == currentId }

/** The device to open with the app: the last one used, or the only one saved. */
internal fun startupServer(servers: List<KnownServer>, lastUsedId: String?): KnownServer? =
    servers.firstOrNull { it.id == lastUsedId } ?: servers.singleOrNull()

/** Choosing the device whose page is already open only returns to it. */
internal fun returnsToOpenRemote(chosen: KnownServer, currentId: String?, open: ServerEndpoint?, remoteReady: Boolean): Boolean =
    remoteReady && chosen.id == currentId && chosen.endpoint == open
