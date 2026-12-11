package org.sonante.remote

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class RemoteWebFailurePolicyTest {
    @Test
    fun onlyMainDocumentFailuresCanCoverTheRemoteInterface() {
        assertTrue(RemoteWebFailurePolicy.shouldShowUnavailable(isForMainFrame = true))
        assertFalse(RemoteWebFailurePolicy.shouldShowUnavailable(isForMainFrame = false))
    }

    @Test
    fun diagnosticsExposeOnlyRouteCategories() {
        assertTrue(RemoteWebFailurePolicy.diagnosticCategory("/api/v1/state") == "state")
        assertTrue(RemoteWebFailurePolicy.diagnosticCategory("/api/v1/library/album-artwork/secret-id") == "artwork")
        assertTrue(RemoteWebFailurePolicy.diagnosticCategory("/api/v1/library/albums?token=secret") == "library")
    }
}
