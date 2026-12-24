package org.sonante.remote

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.app.AlertDialog
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.net.ConnectivityManager
import android.net.Network
import android.net.Uri
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import android.window.OnBackInvokedCallback
import android.window.OnBackInvokedDispatcher
import android.webkit.CookieManager
import android.webkit.SafeBrowsingResponse
import android.webkit.SslErrorHandler
import android.webkit.WebChromeClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.net.wifi.WifiManager
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import java.io.ByteArrayInputStream
import java.nio.charset.StandardCharsets
import java.util.UUID

class MainActivity : Activity() {
    private lateinit var root: FrameLayout
    private lateinit var connectionScreen: ScrollView
    private lateinit var serverListPanel: LinearLayout
    private lateinit var serverList: LinearLayout
    private lateinit var serverFormPanel: LinearLayout
    private lateinit var formTitle: TextView
    private lateinit var remoteScreen: LinearLayout
    private lateinit var webView: WebView
    private lateinit var nameInput: EditText
    private lateinit var addressInput: EditText
    private lateinit var portInput: EditText
    private lateinit var connectionStatus: TextView
    private lateinit var statusPanel: LinearLayout
    private lateinit var statusText: TextView
    private lateinit var loadingIndicator: ProgressBar
    private lateinit var serverStore: KnownServerStore
    private lateinit var discoveryStatus: TextView
    private lateinit var serverNotice: TextView
    private lateinit var discoveredList: LinearLayout

    private val discoveryHandler = Handler(Looper.getMainLooper())
    private val discoveryRegistry = DiscoveryRegistry()
    private val serviceEpochs = ServiceResolutionEpochs()
    private val resolvingServiceKeys = mutableSetOf<String>()
    private val serviceInfoCallbacks = mutableMapOf<String, NsdManager.ServiceInfoCallback>()
    private var nsdManager: NsdManager? = null
    private var discoveryListener: NsdManager.DiscoveryListener? = null
    private var discoveryTimeout: Runnable? = null
    private var multicastLock: WifiManager.MulticastLock? = null
    private var discoveryGeneration = 0
    private var discoveryFinished = false
    private var permissionDialog: AlertDialog? = null
    private var permissionRequestInFlight = false
    private var afterPermissionGranted: (() -> Unit)? = null
    private var foreground = false
    private var resumeServerId: String? = null
    private var pairingCleanup: LocalPairingCleanup? = null
    private var formAdvertisedInstanceId: String? = null
    private var defaultNetwork: Network? = null
    private var networkCallback: ConnectivityManager.NetworkCallback? = null

    private val failedEndpoints = mutableSetOf<ServerEndpoint>()
    private var knownServers = emptyList<KnownServer>()
    private var editingServerId: String? = null
    private var activeServerId: String? = null
    @Volatile private var activeOrigin: ServerEndpoint? = null
    private var apiUnavailable = false
    /** The page of [activeOrigin] is open. It stays open and connected behind the device list. */
    private var remoteReady = false
    /** The device that did not answer. It is tried again when the network or the app returns. */
    private var failedServerId: String? = null
    private var loadTimeout: Runnable? = null
    private var loadInterrupted = false
    private var currentStatusView: TextView? = null
    private var currentState = CurrentServerState.RECONNECTING
    private val currentStateCheck = Runnable { checkCurrentState() }
    private val listOpen: Boolean
        get() = connectionScreen.visibility == View.VISIBLE && serverListPanel.visibility == View.VISIBLE
    private var fullscreenView: View? = null
    private var fullscreenCallback: WebChromeClient.CustomViewCallback? = null
    private var previousSystemUiVisibility = 0
    private var backInvokedCallback: OnBackInvokedCallback? = null
    private var backRequestPending = false
    private val lastConnectionDiagnostic = mutableMapOf<String, Long>()

    private val preferences by lazy { getSharedPreferences(PREFERENCES, MODE_PRIVATE) }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        root = findViewById(R.id.root)
        connectionScreen = findViewById(R.id.connectionScreen)
        serverListPanel = findViewById(R.id.serverListPanel)
        serverList = findViewById(R.id.serverList)
        serverFormPanel = findViewById(R.id.serverFormPanel)
        formTitle = findViewById(R.id.serverFormTitle)
        remoteScreen = findViewById(R.id.remoteScreen)
        webView = findViewById(R.id.remoteWebView)
        nameInput = findViewById(R.id.serverName)
        addressInput = findViewById(R.id.serverAddress)
        portInput = findViewById(R.id.serverPort)
        connectionStatus = findViewById(R.id.connectionStatus)
        statusPanel = findViewById(R.id.remoteStatusPanel)
        statusText = findViewById(R.id.remoteStatusText)
        loadingIndicator = findViewById(R.id.loadingIndicator)
        discoveryStatus = findViewById(R.id.discoveryStatus)
        serverNotice = findViewById(R.id.serverNotice)
        discoveredList = findViewById(R.id.discoveredList)
        serverStore = KnownServerStore(preferences)
        knownServers = serverStore.read()

        applySystemBarInsets(root)
        configureWebView()
        findViewById<Button>(R.id.connectButton).setOnClickListener { saveServerFromForm() }
        findViewById<Button>(R.id.addServerButton).setOnClickListener { showServerForm(null) }
        findViewById<Button>(R.id.discoverButton).setOnClickListener { startDiscovery() }
        findViewById<Button>(R.id.discoverFromFormButton).setOnClickListener {
            showServerPicker(search = false)
            startDiscovery()
        }
        findViewById<Button>(R.id.cancelFormButton).setOnClickListener { showServerPicker() }
        findViewById<Button>(R.id.supportButton).setOnClickListener { showSupportLinks() }
        registerNetworkCallback()
        registerSystemBackCallback()

        val restoredServer = restorationTarget(
            restoreRemote = savedInstanceState?.getBoolean(KEY_WAS_REMOTE) == true,
            activeServerId = savedInstanceState?.getString(KEY_ACTIVE_SERVER_ID),
            knownServers = knownServers,
        )
        if (restoredServer != null) {
            connectTo(restoredServer, userInitiated = false)
        } else {
            showInitialScreen()
        }
    }

    private fun configureWebView() {
        WebView.setWebContentsDebuggingEnabled(BuildConfig.DEBUG)
        CookieManager.getInstance().setAcceptCookie(false)

        webView.settings.apply {
            userAgentString = "$userAgentString SonanteRemoteAndroid"
            blockNetworkLoads = true
            javaScriptEnabled = true
            domStorageEnabled = true
            allowFileAccess = false
            allowContentAccess = false
            javaScriptCanOpenWindowsAutomatically = false
            setSupportMultipleWindows(false)
            mediaPlaybackRequiresUserGesture = true
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
            safeBrowsingEnabled = true
            builtInZoomControls = false
            displayZoomControls = false
            setSupportZoom(false)
        }

        webView.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                if (!request.isForMainFrame) return true
                if (activeOrigin?.permits(request.url) == true) {
                    if (request.hasGesture() && request.method == "GET" &&
                        request.url.encodedPath == "/remote/select-server" &&
                        request.url.encodedQuery == null && request.url.encodedFragment == null
                    ) {
                        // Posted: the page must finish handling its own click first.
                        webView.post { if (remoteReady) showServerPicker() }
                        return true
                    }
                    return false
                }
                showExternalNavigationMessage()
                return true
            }

            override fun shouldInterceptRequest(
                view: WebView,
                request: WebResourceRequest,
            ): WebResourceResponse? {
                val uri = request.url
                val scheme = uri.scheme.orEmpty().lowercase()
                if (activeOrigin != null && !request.isForMainFrame && (scheme == "data" || scheme == "blob")) return null
                return if (activeOrigin?.permits(uri) == true) null else blockedResponse()
            }

            override fun onPageStarted(view: WebView, url: String, favicon: android.graphics.Bitmap?) {
                if (activeOrigin == null || !checkMainDocument(url)) return
                showLoading()
            }

            override fun onPageCommitVisible(view: WebView, url: String) {
                if (activeOrigin == null || !checkMainDocument(url)) return
                view.visibility = View.VISIBLE
                if (!apiUnavailable) remoteOpened()
            }

            override fun onPageFinished(view: WebView, url: String) {
                if (activeOrigin?.permits(Uri.parse(url)) == true && !apiUnavailable) {
                    activeOrigin?.let { failedEndpoints.remove(it) }
                    statusPanel.visibility = View.GONE
                    remoteOpened()
                }
            }

            override fun onReceivedError(
                view: WebView,
                request: WebResourceRequest,
                error: WebResourceError,
            ) {
                logRemoteConnectionFailure("web-error", request.url.path.orEmpty(), error.errorCode)
                if (activeOrigin?.permits(request.url) == true && RemoteWebFailurePolicy.shouldShowUnavailable(request.isForMainFrame)) {
                    showServerFailed()
                }
            }

            override fun onReceivedHttpError(
                view: WebView,
                request: WebResourceRequest,
                errorResponse: WebResourceResponse,
            ) {
                logRemoteConnectionFailure("http-error", request.url.path.orEmpty(), errorResponse.statusCode)
                val failedDocument = RemoteWebFailurePolicy.shouldShowUnavailable(request.isForMainFrame)
                    && errorResponse.statusCode >= 400
                if (failedDocument && activeOrigin?.permits(request.url) == true) {
                    showServerFailed()
                }
            }

            override fun onReceivedSslError(
                view: WebView,
                handler: SslErrorHandler,
                error: android.net.http.SslError,
            ) {
                handler.cancel()
            }

            @SuppressLint("NewApi")
            override fun onSafeBrowsingHit(
                view: WebView,
                request: WebResourceRequest,
                threatType: Int,
                callback: SafeBrowsingResponse,
            ) {
                callback.backToSafety(true)
                showServerFailed()
            }
        }

        webView.webChromeClient = object : WebChromeClient() {
            override fun onShowCustomView(view: View, callback: CustomViewCallback) {
                if (fullscreenView != null) exitFullscreen()
                fullscreenView = view
                fullscreenCallback = callback
                previousSystemUiVisibility = window.decorView.systemUiVisibility
                webView.visibility = View.GONE
                root.addView(
                    view,
                    FrameLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT,
                        ViewGroup.LayoutParams.MATCH_PARENT,
                    ),
                )
                window.decorView.systemUiVisibility = (
                    View.SYSTEM_UI_FLAG_FULLSCREEN or
                        View.SYSTEM_UI_FLAG_HIDE_NAVIGATION or
                        View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                    )
            }

            override fun onHideCustomView() = exitFullscreen()
        }
    }

    private fun showInitialScreen() {
        val server = startupServer(knownServers, preferences.getString(KEY_LAST_SERVER_ID, null))
        if (server == null) showServerPicker() else connectTo(server, userInitiated = false)
    }

    private fun renderServerList() {
        findViewById<View>(R.id.connectionInstructions).visibility = if (knownServers.isEmpty()) View.VISIBLE else View.GONE
        serverList.removeAllViews()
        currentStatusView = null
        currentServerFirst(knownServers, activeServerId.takeIf { remoteReady }).forEach { server ->
            val current = remoteReady && server.id == activeServerId
            val detected = discoveryRegistry.detected(server.endpoint)
            val card = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(dp(16), dp(14), dp(16), dp(12))
                setBackgroundResource(R.drawable.remote_card)
                isFocusable = true
                setOnClickListener { connectTo(server) }
            }
            val name = TextView(this).apply {
                text = detected?.name ?: server.name
                setTextColor(0xFFF6F5F2.toInt())
                textSize = 17f
                setTypeface(typeface, android.graphics.Typeface.BOLD)
            }
            val availability = TextView(this).apply {
                val status = getString(when {
                    detected != null -> R.string.discovery_detected
                    server.endpoint in failedEndpoints -> R.string.last_connection_failed
                    discoveryFinished -> R.string.discovery_not_found
                    else -> R.string.discovery_not_checked
                })
                text = listOfNotNull(equipmentModeLabel(detected?.mode ?: server.mode), status).joinToString(" · ")
                setTextColor(0xFFB6B4AF.toInt())
                textSize = 11f
                setPadding(0, 0, 0, dp(8))
            }
            if (current) {
                currentStatusView = availability
                showCurrentState()
            }
            val actions = deviceActions(this, current, { connectTo(server) }, { showServerForm(server) }, { confirmRemove(server) })
            card.addView(name)
            card.addView(availability)
            card.addView(actions)
            card.addView(actionButton(R.string.clear_pairing) { confirmClearPairing(server) })
            val params = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
            ).apply { bottomMargin = dp(12) }
            serverList.addView(card, params)
        }
        renderDiscoveryResults()
    }

    private fun actionButton(label: Int, action: () -> Unit): Button = deviceButton(this, label, action = action)

    /** Shows the list over the open Remote, which stays connected until another device is chosen. */
    private fun showServerPicker(
        search: Boolean = Build.VERSION.SDK_INT < LOCAL_NETWORK_API || hasLocalNetworkPermission(),
        notice: String? = null,
    ) {
        stopDiscovery(clearResults = true)
        if (!remoteReady) closeRemoteDocument()
        resumeServerId = null
        failedServerId = null
        coverRemote()
        serverFormPanel.visibility = View.GONE
        serverListPanel.visibility = View.VISIBLE
        currentState = CurrentServerState.RECONNECTING
        serverNotice.text = notice.orEmpty()
        serverNotice.visibility = if (notice == null) View.GONE else View.VISIBLE
        renderServerList()
        connectionScreen.scrollTo(0, 0)
        discoveryStatus.setText(R.string.discovery_idle)
        clearConnectionError()
        if (!hasLocalNetworkPermission()) discoveryStatus.setText(R.string.local_permission_needed)
        if (search && foreground && hasLocalNetworkPermission()) beginDiscovery()
        checkCurrentState()
    }

    /** The page is covered, not hidden: a hidden WebView stops asking Sonante for its state. */
    private fun coverRemote() {
        if (fullscreenView != null) exitFullscreen()
        if (!remoteReady) remoteScreen.visibility = View.GONE
        remoteScreen.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        remoteScreen.descendantFocusability = ViewGroup.FOCUS_BLOCK_DESCENDANTS
        webView.clearFocus()
        connectionScreen.visibility = View.VISIBLE
        connectionScreen.bringToFront()
    }

    private fun returnToRemote() {
        stopDiscovery(clearResults = true)
        discoveryHandler.removeCallbacks(currentStateCheck)
        resumeServerId = null
        failedServerId = null
        editingServerId = null
        clearConnectionError()
        connectionScreen.visibility = View.GONE
        remoteScreen.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_AUTO
        remoteScreen.descendantFocusability = ViewGroup.FOCUS_AFTER_DESCENDANTS
        remoteScreen.visibility = View.VISIBLE
        webView.requestFocus()
    }

    private fun remoteOpened() {
        if (remoteReady) return
        remoteReady = true
        failedServerId = null
        preferences.edit().putString(KEY_LAST_SERVER_ID, activeServerId).apply()
    }

    private fun showServerFailed() {
        val server = knownServers.firstOrNull { it.id == activeServerId }
        activeOrigin?.let { failedEndpoints.add(it) }
        apiUnavailable = true
        // Posted: this can come from a WebView callback about the document being closed.
        webView.post {
            if (!apiUnavailable || remoteScreen.visibility != View.VISIBLE || server?.id != activeServerId) return@post
            closeRemoteDocument()
            showServerPicker(notice = getString(R.string.server_not_answering, server?.name ?: getString(R.string.app_name)))
            failedServerId = server?.id
        }
    }

    private fun startLoadTimeout() {
        cancelLoadTimeout()
        val timeout = Runnable {
            loadTimeout = null
            if (activeOrigin == null) return@Runnable
            if (!remoteReady) showServerFailed()
            // A page that drew nothing has no button to change device, so the list opens instead.
            else webView.evaluateJavascript(PAGE_STATE_SCRIPT) { answer ->
                if (remoteReady && !pageHasContent(answer)) showServerFailed()
            }
        }
        loadTimeout = timeout
        discoveryHandler.postDelayed(timeout, LOAD_TIMEOUT_MS)
    }

    private fun cancelLoadTimeout() {
        loadTimeout?.let(discoveryHandler::removeCallbacks)
        loadTimeout = null
    }

    private fun checkCurrentState() {
        discoveryHandler.removeCallbacks(currentStateCheck)
        if (!remoteReady || !foreground || connectionScreen.visibility != View.VISIBLE) return
        webView.evaluateJavascript(PAGE_STATE_SCRIPT) { answer ->
            if (!remoteReady) return@evaluateJavascript
            currentState = currentServerState(answer, hasNetwork = hasNetwork())
            showCurrentState()
        }
        if (!hasNetwork()) {
            currentState = CurrentServerState.LOST
            showCurrentState()
        }
        discoveryHandler.postDelayed(currentStateCheck, CURRENT_STATE_INTERVAL_MS)
    }

    private fun hasNetwork(): Boolean = networkCallback == null || defaultNetwork != null

    private fun showCurrentState() {
        val view = currentStatusView ?: return
        val mode = knownServers.firstOrNull { it.id == activeServerId }?.mode
        val status = getString(when (currentState) {
            CurrentServerState.CONNECTED -> R.string.current_connected
            CurrentServerState.RECONNECTING -> R.string.current_reconnecting
            CurrentServerState.LOST -> R.string.current_lost
            CurrentServerState.PAIRING -> R.string.current_pairing
        })
        val text = listOfNotNull(equipmentModeLabel(mode), status).joinToString(" · ")
        if (view.text.toString() != text) view.text = text
        view.setTextColor(if (currentState == CurrentServerState.CONNECTED) 0xFFDFB749.toInt() else 0xFFB6B4AF.toInt())
    }

    private fun showServerForm(server: KnownServer?, discovered: DiscoveredServer? = null) {
        resumeServerId = null
        failedServerId = null
        stopDiscovery(clearResults = false)
        coverRemote()
        serverListPanel.visibility = View.GONE
        editingServerId = server?.id
        formAdvertisedInstanceId = discovered?.advertisedId ?: server?.advertisedInstanceId
        formTitle.setText(if (server == null) R.string.add_server_title else R.string.edit_server_title)
        nameInput.setText(discovered?.name ?: server?.name.orEmpty())
        addressInput.setText(discovered?.endpoint?.address ?: server?.endpoint?.address.orEmpty())
        portInput.setText(discovered?.endpoint?.port?.toString() ?: server?.endpoint?.port?.toString() ?: DEFAULT_PORT)
        findViewById<Button>(R.id.cancelFormButton).visibility = View.VISIBLE
        serverFormPanel.visibility = View.VISIBLE
        clearConnectionError()
        nameInput.requestFocus()
    }

    private fun saveServerFromForm() {
        clearConnectionError()
        val name = KnownServerCodec.normalizeName(nameInput.text.toString())
        if (name == null) {
            showConnectionError(R.string.invalid_server_name)
            return
        }
        val rawPort = portInput.text.toString().trim().ifEmpty { DEFAULT_PORT }
        val endpoint = ServerEndpoint.parse(addressInput.text.toString().trim(), rawPort)
        if (endpoint == null) {
            showConnectionError(
                if (!ServerEndpoint.isPrivateIpv4(addressInput.text.toString())) {
                    R.string.invalid_address
                } else {
                    R.string.invalid_port
                },
            )
            return
        }
        val duplicate = knownServers.any { it.id != editingServerId && it.endpoint == endpoint }
        if (duplicate) {
            showConnectionError(R.string.duplicate_server)
            return
        }

        val id = editingServerId ?: UUID.randomUUID().toString()
        val updated = KnownServer(id, name, endpoint, formAdvertisedInstanceId, knownServers.firstOrNull { it.id == id && it.endpoint == endpoint }?.mode)
        knownServers = if (editingServerId == null) {
            knownServers + updated
        } else {
            knownServers.map { if (it.id == id) updated else it }
        }
        serverStore.write(knownServers)
        if (id == activeServerId && endpoint != activeOrigin) closeRemoteDocument()
        editingServerId = null
        formAdvertisedInstanceId = null
        if (knownServers.size == 1) connectTo(knownServers.single()) else showServerPicker()
    }

    private fun confirmRemove(server: KnownServer) {
        AlertDialog.Builder(this)
            .setTitle(R.string.remove_server_title)
            .setMessage(getString(R.string.remove_server_message, server.name))
            .setNegativeButton(R.string.cancel, null)
            .setPositiveButton(R.string.remove_server) { _, _ ->
                knownServers = knownServers.filterNot { it.id == server.id }
                serverStore.write(knownServers)
                if (server.id == activeServerId) closeRemoteDocument()
                showServerPicker()
            }
            .show()
    }

    private fun confirmClearPairing(server: KnownServer) {
        AlertDialog.Builder(this)
            .setTitle(R.string.clear_pairing_title)
            .setMessage(getString(R.string.clear_pairing_message, server.endpoint.authority))
            .setNegativeButton(R.string.cancel, null)
            .setPositiveButton(R.string.clear_pairing) { _, _ ->
                if (pairingCleanup != null) return@setPositiveButton
                pairingCleanup = LocalPairingCleanup(this, server.endpoint) { cleared ->
                    pairingCleanup = null
                    // The open page still holds the token in memory.
                    if (cleared && server.endpoint == activeOrigin) {
                        closeRemoteDocument()
                        // Without a page, the Remote would be an empty screen.
                        if (serverFormPanel.visibility != View.VISIBLE || connectionScreen.visibility != View.VISIBLE) showServerPicker()
                    }
                    Toast.makeText(this, if (cleared) R.string.pairing_cleared else R.string.pairing_clear_failed,
                        Toast.LENGTH_LONG).show()
                }.also { it.start() }
            }
            .show()
    }

    private fun connectTo(server: KnownServer) = connectTo(server, userInitiated = true)

    private fun connectTo(server: KnownServer, userInitiated: Boolean) {
        if (pairingCleanup != null) {
            showConnectionError(R.string.pairing_cleanup_pending)
            return
        }
        if (returnsToOpenRemote(server, activeServerId, activeOrigin, remoteReady)) {
            returnToRemote()
            return
        }
        stopDiscovery(clearResults = true)
        clearConnectionError()
        if (!hasLocalNetworkPermission()) {
            closeRemoteDocument()
            showServerPicker(search = false)
            resumeServerId = server.id
            if (userInitiated) requestLocalNetworkAccess(discovery = false) {
                connectTo(server, userInitiated = false)
            }
            return
        }
        resumeServerId = null
        failedServerId = null
        if (activeOrigin != null) closeRemoteDocument()
        activeServerId = server.id
        loadRemote(server.endpoint)
    }

    private fun hasLocalNetworkPermission(): Boolean =
        Build.VERSION.SDK_INT < LOCAL_NETWORK_API ||
            checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK) == PackageManager.PERMISSION_GRANTED

    private fun requestLocalNetworkAccess(discovery: Boolean, onGranted: () -> Unit) {
        if (permissionDialog != null || permissionRequestInFlight) return
        val permission = Manifest.permission.ACCESS_LOCAL_NETWORK
        if (preferences.getBoolean(KEY_PERMISSION_REQUESTED, false) &&
            !shouldShowRequestPermissionRationale(permission)
        ) {
            discoveryStatus.setText(R.string.local_permission_denied)
            permissionDialog = AlertDialog.Builder(this)
                .setMessage(R.string.local_permission_denied)
                .setPositiveButton(R.string.open_app_settings) { _, _ ->
                    openExternal(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName")))
                }
                .setNegativeButton(R.string.cancel, null)
                .create().also { dialog ->
                    dialog.setOnDismissListener { permissionDialog = null }
                    dialog.show()
                }
            return
        }
        permissionDialog = AlertDialog.Builder(this)
            .setTitle(if (discovery) R.string.discovery_permission_title else R.string.local_permission_title)
            .setMessage(if (discovery) R.string.discovery_permission_message else R.string.local_permission_message)
            .setPositiveButton(R.string.local_permission_allow) { _, _ ->
                if (hasLocalNetworkPermission()) {
                    onGranted()
                } else {
                    permissionRequestInFlight = true
                    afterPermissionGranted = onGranted
                    requestPermissions(arrayOf(permission), LOCAL_NETWORK_PERMISSION_REQUEST)
                }
            }
            .setNegativeButton(R.string.cancel, null)
            .create().also { dialog ->
                dialog.setOnDismissListener { permissionDialog = null }
                dialog.show()
            }
    }

    @Deprecated("Permission result callback is kept platform-native.")
    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode != LOCAL_NETWORK_PERMISSION_REQUEST) return
        if (grantResults.isNotEmpty()) preferences.edit().putBoolean(KEY_PERMISSION_REQUESTED, true).apply()
        permissionRequestInFlight = false
        if (foreground) resumeNetworkAccess()
    }

    private fun reconnectSelectedServer() {
        val server = knownServers.firstOrNull { it.id == activeServerId }
        if (server != null) connectTo(server) else showServerPicker()
    }

    private fun startDiscovery() {
        resumeServerId = null
        failedServerId = null
        if (hasLocalNetworkPermission()) beginDiscovery()
        else requestLocalNetworkAccess(discovery = true) { beginDiscovery() }
    }

    private fun beginDiscovery() {
        if (!foreground || !hasLocalNetworkPermission()) return
        stopDiscovery(clearResults = true)
        discoveryFinished = false
        discoveryStatus.setText(R.string.discovering)
        renderServerList()

        val manager = getSystemService(NSD_SERVICE) as? NsdManager
        if (manager == null) {
            discoveryFinished = true
            discoveryStatus.setText(R.string.discovery_unavailable)
            renderServerList()
            return
        }
        nsdManager = manager
        val generation = discoveryGeneration
        val listener = object : NsdManager.DiscoveryListener {
            override fun onDiscoveryStarted(serviceType: String) {
                discoveryHandler.post {
                    if (isCurrentDiscovery(generation, this)) {
                        discoveryStatus.setText(R.string.discovering)
                    }
                }
            }

            override fun onServiceFound(serviceInfo: NsdServiceInfo) {
                val key = serviceKey(serviceInfo)
                val activeListener = this
                discoveryHandler.post {
                    if (!isCurrentDiscovery(generation, activeListener)
                        || serviceInfoCallbacks.containsKey(key)
                        || !resolvingServiceKeys.add(key)
                    ) return@post
                    val revision = serviceEpochs.next(key)
                    if (Build.VERSION.SDK_INT >= ANDROID_14_API) {
                        val callback = object : NsdManager.ServiceInfoCallback {
                            override fun onServiceInfoCallbackRegistrationFailed(errorCode: Int) {
                                discoveryHandler.post {
                                    if (isCurrentDiscovery(generation, activeListener) && serviceEpochs.isCurrent(key, revision)) {
                                        serviceInfoCallbacks.remove(key)
                                        resolvingServiceKeys.remove(key)
                                    }
                                }
                            }

                            override fun onServiceInfoCallbackUnregistered() = Unit

                            override fun onServiceLost() {
                                discoveryHandler.post {
                                    if (!isCurrentDiscovery(generation, activeListener) || !serviceEpochs.isCurrent(key, revision)) return@post
                                    serviceInfoCallbacks.remove(key)?.let { callback ->
                                        if (Build.VERSION.SDK_INT >= ANDROID_14_API) runCatching { manager.unregisterServiceInfoCallback(callback) }
                                    }
                                    resolvingServiceKeys.remove(key)
                                    serviceEpochs.invalidate(key)
                                    discoveryRegistry.remove(key)
                                    renderServerList()
                                }
                            }

                            override fun onServiceUpdated(info: NsdServiceInfo) {
                                publishResolvedService(info, key, generation, activeListener, revision)
                            }
                        }
                        serviceInfoCallbacks[key] = callback
                        try {
                            manager.registerServiceInfoCallback(
                                serviceInfo,
                                java.util.concurrent.Executor { task -> discoveryHandler.post(task) },
                                callback,
                            )
                        } catch (_: RuntimeException) {
                            serviceInfoCallbacks.remove(key)
                            resolvingServiceKeys.remove(key)
                        }
                        return@post
                    }
                    try {
                        val resolveListener = object : NsdManager.ResolveListener {
                            override fun onResolveFailed(info: NsdServiceInfo, errorCode: Int) {
                                discoveryHandler.post {
                                    if (isCurrentDiscovery(generation, activeListener) && serviceEpochs.isCurrent(key, revision)) {
                                        resolvingServiceKeys.remove(key)
                                    }
                                }
                            }

                            override fun onServiceResolved(info: NsdServiceInfo) {
                                publishResolvedService(info, key, generation, activeListener, revision)
                            }
                        }
                        @Suppress("DEPRECATION")
                        manager.resolveService(serviceInfo, resolveListener)
                    } catch (_: RuntimeException) {
                        resolvingServiceKeys.remove(key)
                    }
                }
            }

            override fun onServiceLost(serviceInfo: NsdServiceInfo) {
                val key = serviceKey(serviceInfo)
                discoveryHandler.post {
                    if (!isCurrentDiscovery(generation, this)) return@post
                    serviceEpochs.invalidate(key)
                    serviceInfoCallbacks.remove(key)?.let { callback ->
                        if (Build.VERSION.SDK_INT >= ANDROID_14_API) runCatching { manager.unregisterServiceInfoCallback(callback) }
                    }
                    resolvingServiceKeys.remove(key)
                    discoveryRegistry.remove(key)
                    renderServerList()
                }
            }

            override fun onDiscoveryStopped(serviceType: String) = Unit

            override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) {
                discoveryHandler.post {
                    if (!isCurrentDiscovery(generation, this)) return@post
                    finishDiscovery(generation, failed = true)
                }
            }

            override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) {
                discoveryHandler.post {
                    if (!isCurrentDiscovery(generation, this)) return@post
                    finishDiscovery(generation, failed = true)
                }
            }
        }
        discoveryListener = listener
        if (!acquireMulticastLock()) {
            finishDiscovery(generation, failed = true)
            return
        }
        val timeout = Runnable { finishDiscovery(generation, failed = false) }
        discoveryTimeout = timeout
        discoveryHandler.postDelayed(timeout, DISCOVERY_TIMEOUT_MS)
        try {
            manager.discoverServices(SERVICE_TYPE, NsdManager.PROTOCOL_DNS_SD, listener)
        } catch (_: RuntimeException) {
            finishDiscovery(generation, failed = true)
        }
    }

    private fun isCurrentDiscovery(generation: Int, listener: NsdManager.DiscoveryListener): Boolean =
        generation == discoveryGeneration && discoveryListener === listener

    private fun publishResolvedService(
        info: NsdServiceInfo,
        key: String,
        generation: Int,
        listener: NsdManager.DiscoveryListener,
        revision: Int,
    ) {
        val attributes = info.attributes
        val server = DiscoveryAdvertisementParser.parse(
            serviceKey = serviceKey(info),
            protocol = attributes.utf8("protocol"),
            advertisedId = attributes.utf8("instance_id"),
            advertisedName = attributes.utf8("name"),
            advertisedMode = attributes.utf8("mode"),
            fallbackName = info.serviceName,
            addresses = serviceAddresses(info),
            port = info.port,
        )
        discoveryHandler.post {
            if (!isCurrentDiscovery(generation, listener) || !serviceEpochs.isCurrent(key, revision)) return@post
            resolvingServiceKeys.remove(key)
            if (server != null) {
                discoveryRegistry.upsert(server)
                renderServerList()
            }
        }
    }

    private fun finishDiscovery(generation: Int, failed: Boolean) {
        if (generation != discoveryGeneration) return
        stopDiscovery(clearResults = false)
        discoveryFinished = !failed
        discoveryStatus.setText(when (discoveryOutcome(failed, discoveryRegistry.hasServices())) {
            DiscoveryOutcome.FOUND -> R.string.discovery_finished
            DiscoveryOutcome.EMPTY -> R.string.discovery_empty
            DiscoveryOutcome.UNAVAILABLE -> R.string.discovery_unavailable
        })
        renderServerList()
    }

    private fun stopDiscovery(clearResults: Boolean) {
        discoveryGeneration += 1
        discoveryTimeout?.let(discoveryHandler::removeCallbacks)
        discoveryTimeout = null
        val listener = discoveryListener
        discoveryListener = null
        if (Build.VERSION.SDK_INT >= ANDROID_14_API) {
            serviceInfoCallbacks.values.forEach { callback ->
                runCatching { nsdManager?.unregisterServiceInfoCallback(callback) }
            }
        }
        serviceInfoCallbacks.clear()
        resolvingServiceKeys.clear()
        serviceEpochs.clear()
        if (listener != null) {
            runCatching { nsdManager?.stopServiceDiscovery(listener) }
        }
        multicastLock?.let { lock ->
            runCatching { if (lock.isHeld) lock.release() }
        }
        multicastLock = null
        if (clearResults) {
            discoveryRegistry.clear()
            discoveryFinished = false
        }
    }

    private fun acquireMulticastLock(): Boolean {
        // API 33 devices that manage multicast reception automatically may not need it;
        // the short one-shot lock remains harmless there and covers devices without the extension.
        val needsLock = Build.VERSION.SDK_INT <= ANDROID_13_API
        if (!needsLock) return true
        return runCatching {
            val wifi = applicationContext.getSystemService(WIFI_SERVICE) as WifiManager
            val lock = wifi.createMulticastLock("sonante-remote-discovery")
            lock.setReferenceCounted(false)
            lock.acquire()
            multicastLock = lock
            true
        }.onFailure {
            discoveryStatus.setText(R.string.discovery_unavailable)
        }.getOrDefault(false)
    }

    private fun serviceKey(info: NsdServiceInfo): String = "${info.serviceType}|${info.serviceName}"

    @Suppress("DEPRECATION")
    private fun serviceAddresses(info: NsdServiceInfo): List<String> {
        val addresses = if (Build.VERSION.SDK_INT >= 34) {
            runCatching { info.hostAddresses.map { it.hostAddress.orEmpty() } }.getOrDefault(emptyList())
        } else {
            listOfNotNull(info.host?.hostAddress)
        }
        return addresses
    }

    private fun Map<String, ByteArray>.utf8(key: String): String? =
        this[key]?.let { runCatching { String(it, StandardCharsets.UTF_8) }.getOrNull() }

    private fun renderDiscoveryResults() {
        if (!::discoveredList.isInitialized) return
        discoveredList.removeAllViews()
        discoveryRegistry.snapshot(knownServers).forEach { candidate ->
            val card = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(dp(12), dp(10), dp(12), dp(8))
                setBackgroundResource(R.drawable.remote_card)
            }
            val name = TextView(this).apply {
                text = candidate.name
                setTextColor(0xFFF6F5F2.toInt())
                textSize = 15f
                setTypeface(typeface, android.graphics.Typeface.BOLD)
            }
            val detail = TextView(this).apply {
                text = listOfNotNull(equipmentModeLabel(candidate.mode), getString(R.string.discovered_server_found)).joinToString(" · ")
                setTextColor(0xFFA4A3A0.toInt())
                textSize = 11f
                setPadding(0, dp(3), 0, dp(6))
            }
            card.addView(name)
            card.addView(detail)
            card.addView(actionButton(R.string.use_discovered_server) { confirmDiscoveredServer(candidate) })
            val params = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
            ).apply { bottomMargin = dp(8) }
            discoveredList.addView(card, params)
        }
    }

    private fun confirmDiscoveredServer(candidate: DiscoveredServer) {
        val changedAddress = knownServers.none { it.endpoint == candidate.endpoint } &&
            knownServers.any { it.advertisedInstanceId == candidate.advertisedId }
        val message = if (changedAddress) {
            getString(R.string.connect_changed_address_message, candidate.name, candidate.endpoint.authority)
        } else {
            getString(R.string.connect_discovered_message, candidate.name)
        }
        AlertDialog.Builder(this)
            .setTitle(R.string.connect_discovered_title)
            .setMessage(message)
            .setNegativeButton(R.string.cancel, null)
            .setPositiveButton(R.string.use_discovered_server) { _, _ ->
                val selection = selectDiscoveredServer(knownServers, candidate)
                if (selection == null) {
                    showConnectionError(R.string.invalid_address)
                    return@setPositiveButton
                }
                knownServers = selection.servers
                serverStore.write(knownServers)
                connectTo(selection.selected)
            }
            .show()
    }

    private fun registerNetworkCallback() {
        val connectivity = getSystemService(CONNECTIVITY_SERVICE) as ConnectivityManager
        val callback = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                val previous = defaultNetwork
                defaultNetwork = network
                if (!foreground || !hasLocalNetworkPermission()) return
                val failed = knownServers.firstOrNull { it.id == failedServerId }
                if (failed != null && listOpen) {
                    connectTo(failed, userInitiated = false)
                    return
                }
                if (listOpen && previous != network && (previous != null || discoveryListener == null)) beginDiscovery()
                if (remoteReady) notifyRemoteNetworkEvent(online = true)
            }

            override fun onLost(network: Network) {
                if (defaultNetwork != network) return
                defaultNetwork = null
                if (!foreground) return
                stopDiscovery(clearResults = true)
                if (listOpen) {
                    discoveryStatus.setText(R.string.discovery_network_changed)
                    renderServerList()
                }
                notifyRemoteNetworkEvent(online = false)
                checkCurrentState()
            }
        }
        networkCallback = callback
        runCatching { connectivity.registerDefaultNetworkCallback(callback, discoveryHandler) }
            .onFailure { networkCallback = null }
    }

    private fun logRemoteConnectionFailure(event: String, path: String, code: Int) {
        if (!::webView.isInitialized || !::remoteScreen.isInitialized || remoteScreen.visibility != View.VISIBLE) return
        val category = if (path.isEmpty()) "network" else RemoteWebFailurePolicy.diagnosticCategory(path)
        webView.post {
            val optIn = "(function(){try{return localStorage.getItem('sonante.remote.connectionDiagnostics')==='1'}catch(_){return false}})()"
            webView.evaluateJavascript(optIn) { enabled ->
                if (enabled == "true") {
                    val key = "$event:$category"
                    val now = SystemClock.elapsedRealtime()
                    val last = lastConnectionDiagnostic[key]
                    if (last == null || now - last >= 5_000) {
                        lastConnectionDiagnostic[key] = now
                        Log.d("SonanteRemote", "[RemoteConnection] event=$event category=$category code=$code")
                    }
                }
            }
        }
    }

    private fun notifyRemoteNetworkEvent(online: Boolean) {
        if (!::webView.isInitialized || remoteScreen.visibility != View.VISIBLE) return
        val script = if (online) {
            "window.dispatchEvent(new Event('online'))"
        } else {
            "window.dispatchEvent(new Event('offline'))"
        }
        webView.post {
            if (foreground && hasLocalNetworkPermission() && activeOrigin != null &&
                remoteScreen.visibility == View.VISIBLE && online == (defaultNetwork != null)
            ) webView.evaluateJavascript(script, null)
        }
    }

    private fun closeRemoteDocument() {
        cancelLoadTimeout()
        discoveryHandler.removeCallbacks(currentStateCheck)
        remoteReady = false
        activeServerId = null
        activeOrigin = null
        if (fullscreenView != null) exitFullscreen()
        webView.visibility = View.INVISIBLE
        webView.settings.blockNetworkLoads = true
        webView.stopLoading()
        webView.onPause()
        webView.loadUrl("about:blank")
        webView.clearHistory()
    }

    private fun checkMainDocument(url: String): Boolean {
        if (activeOrigin?.permits(Uri.parse(url)) == true) return true
        if (url == "about:blank") return false
        closeRemoteDocument()
        webView.post { if (activeOrigin == null) showServerPicker(notice = getString(R.string.external_blocked)) }
        return false
    }

    private fun loadRemote(origin: ServerEndpoint) {
        webView.visibility = View.INVISIBLE
        webView.stopLoading()
        activeOrigin = origin
        webView.settings.blockNetworkLoads = false
        apiUnavailable = false
        connectionStatus.visibility = View.GONE
        returnToRemote()
        webView.onResume()
        webView.resumeTimers()
        showLoading()
        webView.stopLoading()
        webView.clearHistory()
        startLoadTimeout()
        webView.loadUrl("${origin.origin}/")
    }

    private fun blockedResponse(): WebResourceResponse = WebResourceResponse(
        "text/plain",
        "UTF-8",
        403,
        "Blocked",
        mapOf("Cache-Control" to "no-store"),
        ByteArrayInputStream(ByteArray(0)),
    )

    private fun showSupportLinks() {
        val labels = arrayOf(R.string.privacy_policy, R.string.official_site, R.string.public_repository, R.string.technical_support)
        val links = arrayOf(
            "https://tiagoalam.github.io/Sonante/privacy.html",
            "https://tiagoalam.github.io/Sonante/",
            "https://github.com/tiagoalam/Sonante",
            "https://github.com/tiagoalam/Sonante/issues",
        )
        AlertDialog.Builder(this)
            .setTitle(R.string.support_links)
            .setItems(labels.map { getString(it) }.toTypedArray()) { _, index ->
                openExternal(Intent(Intent.ACTION_VIEW, Uri.parse(links[index])).addCategory(Intent.CATEGORY_BROWSABLE))
            }
            .setNegativeButton(R.string.cancel, null)
            .show()
    }

    private fun openExternal(intent: Intent) {
        try {
            startActivity(intent)
        } catch (_: ActivityNotFoundException) {
            Toast.makeText(this, R.string.external_link_unavailable, Toast.LENGTH_SHORT).show()
        }
    }

    private fun showExternalNavigationMessage() {
        Toast.makeText(this, R.string.external_blocked, Toast.LENGTH_SHORT).show()
    }

    private fun showLoading() {
        statusText.setText(R.string.loading)
        loadingIndicator.visibility = View.VISIBLE
        statusPanel.visibility = View.VISIBLE
    }

    private fun showConnectionError(message: Int) {
        if (serverFormPanel.visibility != View.VISIBLE) {
            Toast.makeText(this, message, Toast.LENGTH_LONG).show()
            return
        }
        connectionStatus.setText(message)
        connectionStatus.visibility = View.VISIBLE
    }

    private fun clearConnectionError() {
        connectionStatus.text = ""
        connectionStatus.visibility = View.GONE
    }

    private fun exitFullscreen() {
        val view = fullscreenView ?: return
        (view.parent as? ViewGroup)?.removeView(view)
        fullscreenView = null
        webView.visibility = View.VISIBLE
        window.decorView.systemUiVisibility = previousSystemUiVisibility
        val callback = fullscreenCallback
        fullscreenCallback = null
        callback?.onCustomViewHidden()
    }

    private fun applySystemBarInsets(view: View) {
        if (Build.VERSION.SDK_INT < 35) return
        val left = view.paddingLeft
        val top = view.paddingTop
        val right = view.paddingRight
        val bottom = view.paddingBottom
        view.setOnApplyWindowInsetsListener { target, insets ->
            val bars = insets.getInsets(WindowInsets.Type.systemBars())
            target.setPadding(left + bars.left, top + bars.top, right + bars.right, bottom + bars.bottom)
            insets
        }
        view.requestApplyInsets()
    }

    private fun dp(value: Int): Int = (value * resources.displayMetrics.density).toInt()

    override fun onSaveInstanceState(outState: Bundle) {
        outState.putBoolean(KEY_WAS_REMOTE, remoteScreen.visibility == View.VISIBLE)
        outState.putString(KEY_ACTIVE_SERVER_ID, activeServerId)
        super.onSaveInstanceState(outState)
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        if (::root.isInitialized) root.requestApplyInsets()
        if (::webView.isInitialized) webView.requestLayout()
    }

    override fun onPause() {
        foreground = false
        loadInterrupted = activeOrigin != null && !remoteReady
        cancelLoadTimeout()
        discoveryHandler.removeCallbacks(currentStateCheck)
        stopDiscovery(clearResults = true)
        if (listOpen) {
            discoveryStatus.setText(R.string.discovery_idle)
            renderServerList()
        }
        if (Build.VERSION.SDK_INT >= LOCAL_NETWORK_API) webView.settings.blockNetworkLoads = true
        webView.onPause()
        webView.pauseTimers()
        super.onPause()
    }

    override fun onResume() {
        super.onResume()
        foreground = true
        webView.resumeTimers()
        resumeNetworkAccess()
    }

    private fun resumeNetworkAccess() {
        if (permissionRequestInFlight) return
        val continuation = afterPermissionGranted
        afterPermissionGranted = null
        if (!hasLocalNetworkPermission()) {
            if (remoteScreen.visibility == View.VISIBLE) {
                val serverId = activeServerId
                closeRemoteDocument()
                showServerPicker(search = false)
                resumeServerId = serverId
            }
            discoveryStatus.setText(if (continuation == null) R.string.local_permission_needed else R.string.local_permission_denied)
            return
        }
        if (continuation != null) {
            continuation()
            return
        }
        knownServers.firstOrNull { it.id == (resumeServerId ?: failedServerId) }?.let {
            connectTo(it, userInitiated = false)
            return
        }
        if (remoteScreen.visibility == View.VISIBLE && activeOrigin != null) {
            webView.settings.blockNetworkLoads = false
            webView.onResume()
            if (loadInterrupted) reconnectSelectedServer()
        }
        checkCurrentState()
        if (listOpen && discoveryListener == null) beginDiscovery()
    }

    @Suppress("DEPRECATION")
    @SuppressLint("GestureBackNavigation")
    override fun onBackPressed() {
        handleSystemBack()
    }

    private fun registerSystemBackCallback() {
        if (Build.VERSION.SDK_INT < 33) return
        val callback = OnBackInvokedCallback { handleSystemBack() }
        backInvokedCallback = callback
        onBackInvokedDispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, callback)
    }

    private fun handleSystemBack() {
        if (backRequestPending) return
        when (backTarget(
            fullscreen = fullscreenView != null,
            formOpen = connectionScreen.visibility == View.VISIBLE && serverFormPanel.visibility == View.VISIBLE,
            listOpen = listOpen,
            remoteReady = remoteReady,
            hasServers = knownServers.isNotEmpty(),
        )) {
            BackTarget.EXIT_FULLSCREEN -> exitFullscreen()
            BackTarget.SERVER_LIST -> showServerPicker()
            BackTarget.RETURN_TO_REMOTE -> returnToRemote()
            BackTarget.BACKGROUND -> moveTaskToBack(true)
            BackTarget.ASK_PAGE -> askPageToGoBack()
        }
    }

    private fun askPageToGoBack() {
        backRequestPending = true
        val finish = { handled: Boolean ->
            if (backRequestPending) {
                backRequestPending = false
                if (!handled) moveTaskToBack(true)
            }
        }
        // A page that stopped answering must not take the back gesture away.
        val timeout = Runnable { finish(false) }
        discoveryHandler.postDelayed(timeout, BACK_TIMEOUT_MS)
        webView.evaluateJavascript(PAGE_BACK_SCRIPT) { result ->
            discoveryHandler.removeCallbacks(timeout)
            finish(pageHandledBack(result))
        }
    }

    override fun onDestroy() {
        permissionDialog?.dismiss()
        discoveryHandler.removeCallbacksAndMessages(null)
        pairingCleanup?.cancel()
        pairingCleanup = null
        backInvokedCallback?.let { callback ->
            if (Build.VERSION.SDK_INT >= 33) onBackInvokedDispatcher.unregisterOnBackInvokedCallback(callback)
        }
        stopDiscovery(clearResults = true)
        networkCallback?.let { callback ->
            runCatching {
                (getSystemService(CONNECTIVITY_SERVICE) as ConnectivityManager)
                    .unregisterNetworkCallback(callback)
            }
        }
        networkCallback = null
        if (::webView.isInitialized) {
            if (fullscreenView != null) exitFullscreen()
            webView.stopLoading()
            webView.onPause()
            webView.pauseTimers()
            webView.webChromeClient = null
            webView.webViewClient = WebViewClient()
            webView.removeAllViews()
            webView.destroy()
        }
        super.onDestroy()
    }

    companion object {
        private const val PREFERENCES = "sonante_remote"
        private const val KEY_WAS_REMOTE = "was_remote_screen"
        private const val KEY_ACTIVE_SERVER_ID = "active_server_id"
        private const val KEY_LAST_SERVER_ID = "last_server_id_v1"
        private const val LOAD_TIMEOUT_MS = 10_000L
        private const val CURRENT_STATE_INTERVAL_MS = 1_000L
        private const val BACK_TIMEOUT_MS = 1_500L
        private const val DEFAULT_PORT = "8787"
        private const val KEY_PERMISSION_REQUESTED = "local_network_permission_requested"
        private const val LOCAL_NETWORK_API = 37
        private const val LOCAL_NETWORK_PERMISSION_REQUEST = 37
        private const val ANDROID_13_API = 33
        private const val ANDROID_14_API = 34
        private const val SERVICE_TYPE = "_sonante._tcp."
        private const val DISCOVERY_TIMEOUT_MS = 15_000L
    }
}
