package org.sonante.remote

/** Restores the remote screen only when its saved server still exists. */
internal fun restorationTarget(
    restoreRemote: Boolean,
    activeServerId: String?,
    knownServers: List<KnownServer>,
): KnownServer? {
    if (!restoreRemote || activeServerId == null) return null
    return knownServers.firstOrNull { it.id == activeServerId }
}
