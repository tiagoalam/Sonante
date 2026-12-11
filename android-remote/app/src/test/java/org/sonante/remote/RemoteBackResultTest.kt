package org.sonante.remote

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class RemoteBackResultTest {
    @Test
    fun onlyAnExplicitReactHandledResultKeepsTheCurrentRemoteScreen() {
        assertFalse(shouldReturnToServerPicker("true"))
        assertTrue(shouldReturnToServerPicker("false"))
        assertTrue(shouldReturnToServerPicker(null))
        assertTrue(shouldReturnToServerPicker("null"))
    }
}
