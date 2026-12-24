package org.sonante.remote

import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.res.Configuration
import android.webkit.WebView
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import java.io.BufferedReader
import java.io.Closeable
import java.io.InputStreamReader
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.nio.charset.StandardCharsets
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference

@RunWith(AndroidJUnit4::class)
class MainActivityWebViewLifecycleTest {
    private var scenario: ActivityScenario<MainActivity>? = null
    private var fixtureServer: SyntheticHttpServer? = null
    private var preferences: android.content.SharedPreferences? = null
    private var previousServerList: String? = null
    private var hadServerList = false

    @Before
    fun setUp() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        preferences = context.getSharedPreferences("sonante_remote", Context.MODE_PRIVATE)
        hadServerList = preferences!!.contains("known_servers_v1")
        previousServerList = preferences!!.getString("known_servers_v1", null)
        fixtureServer = SyntheticHttpServer()
        preferences!!.edit()
            .putString("known_servers_v1", "sonante-servers-v1")
            .commit()
    }

    @Test
    fun rotationKeepsTheSyntheticRemoteDocumentAndWebViewAlive() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        assumeLocalNetworkAccess(context)
        val launched = ActivityScenario.launch<MainActivity>(Intent(context, MainActivity::class.java))
        scenario = launched
        // Keep the fixture private to this emulator; production server entry still rejects loopback.
        val fixture = KnownServer(
            id = "core09-loopback-fixture",
            name = "CORE-09 synthetic server",
            endpoint = ServerEndpoint("127.0.0.1", fixtureServer!!.port),
        )
        val connectTo = MainActivity::class.java.getDeclaredMethod("connectTo", KnownServer::class.java)
            .apply { isAccessible = true }
        launched.onActivity { activity -> connectTo.invoke(activity, fixture) }
        val initialActivity = AtomicReference<MainActivity>()
        launched.onActivity { activity -> initialActivity.set(activity) }
        val activityBeforeRotation = initialActivity.get()
        val webView = activityBeforeRotation.findViewById<WebView>(R.id.remoteWebView)
        assertNotNull("Remote WebView should be present", webView)
        assertTrue("synthetic page should load", waitForJavascript(launched, "document.readyState === 'complete'"))

        val currentUrl = AtomicReference<String?>()
        launched.onActivity { activity -> currentUrl.set(activity.findViewById<WebView>(R.id.remoteWebView).url) }
        assertEquals("http fixture should be selected", fixtureServer!!.url, currentUrl.get())
        assertTrue("fixture marker should be present", waitForJavascript(launched, "window.__core09Fixture === 'loaded'"))
        assertEquals(
            "retained",
            evaluateJavascript(launched, "window.__core09Fixture = 'retained'; window.__core09Fixture"),
        )

        launched.onActivity { activity ->
            activity.findViewById<WebView>(R.id.remoteWebView)
                .evaluateJavascript("window.location.href='https://example.com/'", null)
        }
        Thread.sleep(500)
        launched.onActivity { activity -> currentUrl.set(activity.findViewById<WebView>(R.id.remoteWebView).url) }
        assertEquals("external navigation must stay blocked", fixtureServer!!.url, currentUrl.get())

        launched.moveToState(androidx.lifecycle.Lifecycle.State.CREATED)
        launched.moveToState(androidx.lifecycle.Lifecycle.State.RESUMED)
        assertEquals("retained", evaluateJavascript(launched, "window.__core09Fixture"))

        launched.onActivity { it.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_PORTRAIT }
        assertTrue("emulator should enter portrait", waitForOrientation(launched, Configuration.ORIENTATION_PORTRAIT))
        launched.onActivity { it.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE }
        assertTrue("emulator should enter landscape", waitForOrientation(launched, Configuration.ORIENTATION_LANDSCAPE))

        val activityAfterRotation = AtomicReference<MainActivity>()
        launched.onActivity { activityAfterRotation.set(it) }
        assertSame("rotation must retain the Activity instance", activityBeforeRotation, activityAfterRotation.get())
        assertFalse("rotation must not recreate the Activity", activityAfterRotation.get().isChangingConfigurations)
        assertSame(
            "rotation must retain the WebView instance",
            webView,
            activityAfterRotation.get().findViewById(R.id.remoteWebView),
        )
        assertEquals("rotation must retain the active document state", "retained", evaluateJavascript(launched, "window.__core09Fixture"))
        assertNull("synthetic server should remain healthy", fixtureServer!!.failure)
    }

    @Test
    fun connectionScreenOffersHelpWithoutAServer() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val launched = ActivityScenario.launch<MainActivity>(Intent(context, MainActivity::class.java))
        scenario = launched
        launched.onActivity { activity ->
            assertTrue(activity.findViewById<android.view.View>(R.id.supportButton).isShown)
            assertTrue(activity.findViewById<android.view.View>(R.id.connectionInstructions).isShown)
        }
    }

    @Test
    fun blocksDirectExternalResourcesAndKeepsTheSelectedDocument() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        assumeLocalNetworkAccess(context)
        val launched = ActivityScenario.launch<MainActivity>(Intent(context, MainActivity::class.java))
        scenario = launched
        val fixture = KnownServer("fixture", "Synthetic server", ServerEndpoint("127.0.0.1", fixtureServer!!.port))
        val connect = MainActivity::class.java.getDeclaredMethod("connectTo", KnownServer::class.java)
            .apply { isAccessible = true }
        SyntheticHttpServer().use { external ->
            launched.onActivity { connect.invoke(it, fixture) }
            assertTrue(waitForJavascript(launched, "window.__core09Fixture === 'loaded'"))
            evaluateJavascript(launched, """
                window.externalResourceDone = false;
                const script = document.createElement('script');
                script.onerror = () => window.externalResourceDone = true;
                script.onload = () => window.externalResourceDone = true;
                script.src = '${external.url}external.js';
                document.head.appendChild(script);
            """.trimIndent())
            assertTrue(waitForJavascript(launched, "window.externalResourceDone"))
            assertEquals(0, external.requests.get())
            assertEquals("loaded", evaluateJavascript(launched, "window.__core09Fixture"))
        }
    }

    @Test
    fun blocksTopLevelRedirectToAnotherOrigin() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        assumeLocalNetworkAccess(context)
        val launched = ActivityScenario.launch<MainActivity>(Intent(context, MainActivity::class.java))
        scenario = launched
        val fixture = KnownServer("fixture", "Synthetic server", ServerEndpoint("127.0.0.1", fixtureServer!!.port))
        val connect = MainActivity::class.java.getDeclaredMethod("connectTo", KnownServer::class.java)
            .apply { isAccessible = true }
        SyntheticHttpServer().use { external ->
            fixtureServer!!.redirectTarget = external.url
            launched.onActivity { connect.invoke(it, fixture) }
            assertTrue(waitForJavascript(launched, "window.__core09Fixture === 'loaded'"))
            evaluateJavascript(launched, "location.assign('/fixture-redirect'); true")
            val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(8)
            while (fixtureServer!!.redirects.get() == 0 && System.nanoTime() < deadline) Thread.sleep(100)
            assertEquals(1, fixtureServer!!.redirects.get())
            assertTrue(waitForJavascript(launched, "location.origin === '${fixture.endpoint.origin}'"))
            assertEquals(0, external.requests.get())
        }
    }

    private fun assumeLocalNetworkAccess(context: Context) {
        org.junit.Assume.assumeTrue(
            android.os.Build.VERSION.SDK_INT < 37 ||
                context.checkSelfPermission("android.permission.ACCESS_LOCAL_NETWORK") ==
                android.content.pm.PackageManager.PERMISSION_GRANTED,
        )
    }

    @After
    fun tearDown() {
        scenario?.onActivity { it.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED }
        scenario?.close()
        fixtureServer?.close()
        preferences?.edit()?.apply {
            if (hadServerList) putString("known_servers_v1", previousServerList) else remove("known_servers_v1")
        }?.commit()
        scenario = null
        fixtureServer = null
        preferences = null
        previousServerList = null
        hadServerList = false
    }

    private fun waitForOrientation(scenario: ActivityScenario<MainActivity>, orientation: Int): Boolean {
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(8)
        val matches = AtomicReference(false)
        while (System.nanoTime() < deadline) {
            scenario.onActivity { matches.set(it.resources.configuration.orientation == orientation) }
            if (matches.get()) return true
            Thread.sleep(100)
        }
        return false
    }

    private fun waitForJavascript(scenario: ActivityScenario<MainActivity>, expression: String): Boolean {
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(12)
        while (System.nanoTime() < deadline) {
            if (runCatching { evaluateJavascript(scenario, expression) }.getOrNull() == "true") return true
            Thread.sleep(100)
        }
        return false
    }

    private fun evaluateJavascript(scenario: ActivityScenario<MainActivity>, expression: String): String? {
        val result = AtomicReference<String?>()
        val completed = CountDownLatch(1)
        scenario.onActivity { activity ->
            activity.findViewById<WebView>(R.id.remoteWebView).evaluateJavascript(expression) {
                result.set(it?.removeSurrounding("\""))
                completed.countDown()
            }
        }
        assertTrue("WebView JavaScript callback timed out", completed.await(5, TimeUnit.SECONDS))
        return result.get()
    }

    private class SyntheticHttpServer : Closeable {
        private val server = ServerSocket().apply {
            reuseAddress = true
            bind(InetSocketAddress(InetAddress.getByName("127.0.0.1"), 0), 4)
            soTimeout = 500
        }
        @Volatile private var running = true
        @Volatile var failure: Throwable? = null
            private set
        private val worker = Thread(::serve, "core09-synthetic-http").apply {
            isDaemon = true
            start()
        }

        val requests = java.util.concurrent.atomic.AtomicInteger()
        val redirects = java.util.concurrent.atomic.AtomicInteger()
        @Volatile var redirectTarget: String? = null
        val port: Int get() = server.localPort
        val url: String get() = "http://${server.inetAddress.hostAddress}:$port/"

        private fun serve() {
            while (running) {
                try {
                    server.accept().use { client ->
                        requests.incrementAndGet()
                        client.soTimeout = 2_000
                        val reader = BufferedReader(InputStreamReader(client.getInputStream(), StandardCharsets.US_ASCII))
                        val requestLine = reader.readLine()
                        while (reader.readLine()?.isNotEmpty() == true) Unit
                        val redirect = redirectTarget
                        if (requestLine == "GET /fixture-redirect HTTP/1.1" && redirect != null) {
                            val headers = "HTTP/1.1 302 Found\r\nLocation: $redirect\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            redirects.incrementAndGet()
                            client.getOutputStream().write(headers.toByteArray(StandardCharsets.US_ASCII))
                            return@use
                        }
                        val body = """<!doctype html><html><head><meta name="viewport" content="width=device-width,initial-scale=1"><title>CORE-09 fixture</title><script>window.__core09Fixture='loaded';</script></head><body><main class="pair-card">Synthetic Android WebView fixture</main></body></html>"""
                        val bytes = body.toByteArray(StandardCharsets.UTF_8)
                        val output = client.getOutputStream()
                        output.write("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nConnection: close\r\nContent-Length: ${bytes.size}\r\n\r\n".toByteArray(StandardCharsets.US_ASCII))
                        output.write(bytes)
                        output.flush()
                    }
                } catch (_: java.net.SocketTimeoutException) {
                    // Periodically observe close without keeping a timer alive after the test.
                } catch (error: java.net.SocketException) {
                    if (running) failure = error
                } catch (error: Exception) {
                    if (running) failure = error
                }
            }
        }

        override fun close() {
            running = false
            server.close()
            worker.join(1_000)
        }
    }
}
