package org.sonante.remote

import android.annotation.SuppressLint
import android.util.Log
import android.webkit.WebStorage
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference

@RunWith(AndroidJUnit4::class)
class LocalPairingCleanupTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val origin = ServerEndpoint("127.0.0.1", 41231)
    private val otherOrigin = ServerEndpoint("127.0.0.1", 41232)

    @Test
    fun clearsOnlyTheTokenForTheExactOriginWithoutAServer() {
        val seed = "localStorage.setItem('sonante.remote.token.v1', 'fixture'); localStorage.setItem('preference', 'kept'); true"
        val tokenMissing = "localStorage.getItem('sonante.remote.token.v1') === null"
        try {
            assertEquals("true", evaluate(origin, seed))
            assertEquals("true", evaluate(otherOrigin, seed))
            instrumentation.runOnMainSync { WebStorage.getInstance().deleteOrigin(origin.origin) }
            val legacyTokenMissing = evaluate(origin, tokenMissing) == "true"
            Log.i("LocalPairingCleanupTest", "Legacy deleteOrigin removed fixture token: $legacyTokenMissing")
            assertEquals("true", evaluate(origin, seed))
            val completed = CountDownLatch(1)
            val cleared = AtomicReference(false)
            instrumentation.runOnMainSync {
                LocalPairingCleanup(instrumentation.targetContext, origin) {
                    cleared.set(it)
                    completed.countDown()
                }.start()
            }
            assertTrue(completed.await(8, TimeUnit.SECONDS))
            assertTrue(cleared.get())
            assertEquals("true", evaluate(origin, "$tokenMissing && localStorage.getItem('preference') === 'kept'"))
            assertEquals("false", evaluate(otherOrigin, tokenMissing))
        } finally {
            evaluate(origin, "localStorage.clear()")
            evaluate(otherOrigin, "localStorage.clear()")
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun evaluate(endpoint: ServerEndpoint, script: String): String? {
        val completed = CountDownLatch(1)
        val result = AtomicReference<String?>()
        val view = AtomicReference<WebView>()
        instrumentation.runOnMainSync {
            view.set(WebView(instrumentation.targetContext).apply {
                settings.blockNetworkLoads = true
                settings.javaScriptEnabled = true
                settings.domStorageEnabled = true
                webViewClient = object : WebViewClient() {
                    override fun onPageFinished(view: WebView, url: String) {
                        if (url != "${endpoint.origin}/") return
                        view.evaluateJavascript(script) {
                            result.set(it)
                            completed.countDown()
                        }
                    }
                }
                loadDataWithBaseURL("${endpoint.origin}/", "<!doctype html><title></title>", "text/html", "UTF-8", "${endpoint.origin}/")
            })
        }
        try {
            assertTrue(completed.await(8, TimeUnit.SECONDS))
            return result.get()
        } finally {
            instrumentation.runOnMainSync { view.get().destroy() }
        }
    }
}
