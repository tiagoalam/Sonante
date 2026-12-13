package org.sonante.remote

import android.annotation.SuppressLint
import android.content.Context
import android.os.Handler
import android.os.Looper
import android.webkit.WebView
import android.webkit.WebViewClient

/**
 * A local document with the exact server origin can access its localStorage without
 * contacting the server. WebStorage.deleteOrigin only promises to remove Web SQL data.
 */
internal class LocalPairingCleanup(
    context: Context,
    private val endpoint: ServerEndpoint,
    private val onComplete: (Boolean) -> Unit,
) {
    private val view = WebView(context)
    private val handler = Handler(Looper.getMainLooper())
    private val timeout = Runnable { finish(false) }
    private var finished = false

    @SuppressLint("SetJavaScriptEnabled")
    fun start() {
        view.settings.apply {
            blockNetworkLoads = true
            allowFileAccess = false
            allowContentAccess = false
            domStorageEnabled = true
            javaScriptEnabled = true
        }
        view.webViewClient = object : WebViewClient() {
            override fun onPageFinished(view: WebView, url: String) {
                if (finished || url != "${endpoint.origin}/") return
                view.evaluateJavascript(
                    """(() => {
                        if (window.origin !== '${endpoint.origin}') return false;
                        localStorage.removeItem('sonante.remote.token.v1');
                        return localStorage.getItem('sonante.remote.token.v1') === null;
                    })()""",
                ) { finish(it == "true") }
            }
        }
        handler.postDelayed(timeout, 5_000)
        view.loadDataWithBaseURL("${endpoint.origin}/", "<!doctype html><title></title>", "text/html", "UTF-8", "${endpoint.origin}/")
    }

    fun cancel() = finish(false, notify = false)

    private fun finish(success: Boolean, notify: Boolean = true) {
        if (finished) return
        finished = true
        handler.removeCallbacks(timeout)
        view.destroy()
        if (notify) onComplete(success)
    }
}
