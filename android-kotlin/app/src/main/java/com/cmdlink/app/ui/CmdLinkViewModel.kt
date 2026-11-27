package com.cmdlink.app.ui

import android.app.Application
import android.net.Uri
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.cmdlink.app.data.CmdLinkClient
import com.cmdlink.app.data.DeviceRuntimeStatus
import com.cmdlink.app.data.FileTransferManager
import com.cmdlink.app.data.FilesClient
import com.cmdlink.app.data.FsEntry
import com.cmdlink.app.data.HostConnection
import com.cmdlink.app.data.HostUrlHelper
import com.cmdlink.app.data.LanDiscovery
import com.cmdlink.app.data.LaunchMode
import com.cmdlink.app.data.PrefsStore
import com.cmdlink.app.data.ProbeStatus
import com.cmdlink.app.data.SavedLaptop
import com.cmdlink.app.data.SessionInfo
import com.cmdlink.app.data.ShellPreset
import com.cmdlink.app.data.VerifyInfo
import com.cmdlink.app.rd.RemoteDesktopController
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

class CmdLinkViewModel(application: Application) : AndroidViewModel(application) {
    private val prefs = PrefsStore(application)
    private val client = CmdLinkClient()
    private val filesClient = FilesClient()
    private val connCtrl = ConnectionController(client)
    private var connectJob: Job? = null
    private var previewJob: Job? = null
    private var pendingTargetTab: AppScreen? = null
    private var pendingShareAction: (suspend (HostConnection) -> Unit)? = null
    private var wasBackgrounded = false

    private val _state = MutableStateFlow(
        AppUiState(
            preferredLandingTab = AppScreen.fromLandingKey(prefs.preferredLandingTab()),
            autoEnterPreferredMode = prefs.autoEnterPreferredMode(),
            hasSeenRdGestureGuide = prefs.hasSeenRdGestureGuide(),
            darkTheme = prefs.isDarkTheme(),
            fontSp = prefs.terminalFontSp(),
            wordWrap = prefs.wordWrap(),
            autoScroll = prefs.autoScroll(),
            autoRefreshEnabled = prefs.autoRefresh(),
            snippets = prefs.loadSnippets()
        )
    )
    val state: StateFlow<AppUiState> = _state.asStateFlow()

    val fleet = FleetController(application, viewModelScope, { _state.value }, { fn -> _state.update(fn) }, ::showBanner)

    val files = FilesController(
        client = filesClient, scope = viewModelScope, connProvider = { _state.value.activeConnection },
        currentState = { _state.value.filesState }, updateState = { fn -> _state.update { it.copy(filesState = fn(it.filesState)) } }, onBanner = ::showBanner
    )

    val transfers = FileTransferManager(
        appContext = application, client = filesClient, scope = viewModelScope,
        onUploadComplete = { destDir -> if (_state.value.filesState.currentPath.equals(destDir, ignoreCase = true)) files.refresh() },
        onBanner = ::showBanner
    )
    val transferState = transfers.state

    val rdCtrl = RemoteDesktopController(application, viewModelScope, onBanner = ::showBanner)

    val terminal = TerminalController(
        client = client, scope = viewModelScope, isDarkProvider = { _state.value.darkTheme },
        shouldAutoReconnect = {
            val cur = _state.value
            cur.activeConnection != null && cur.activeSession != null && !cur.wsConnected && cur.sessionAlive && !wasBackgrounded
        },
        onUpdate = { upd ->
            _state.update { cur ->
                cur.copy(
                    terminalSnapshot = upd.snapshot ?: cur.terminalSnapshot, terminalTitle = upd.title ?: cur.terminalTitle,
                    terminalMode = upd.mode ?: cur.terminalMode, wsConnected = upd.connected ?: cur.wsConnected,
                    wsStatus = upd.status ?: cur.wsStatus, sessionAlive = upd.alive ?: cur.sessionAlive,
                    bannerMessage = upd.banner ?: cur.bannerMessage, bannerSeq = if (upd.banner != null) cur.bannerSeq + 1L else cur.bannerSeq,
                    hasMoreTerminalHistory = upd.hasMoreHistory ?: cur.hasMoreTerminalHistory,
                    loadingTerminalHistory = upd.loadingHistory ?: cur.loadingTerminalHistory,
                    historyAutoLoadPaused = upd.historyAutoPaused ?: cur.historyAutoLoadPaused
                )
            }
        }
    )

    val sessionFlow: SessionFlowController = SessionFlowController(
        client, terminal, viewModelScope, { _state.value }, { fn -> _state.update(fn) }, ::showBanner,
        onBeforeOpenSession = { sessionFlow.stopTelemetryLoop(); rdCtrl.pauseStream() }
    )

    init {
        val laptops = fleet.loadLaptops()
        val saved = prefs.loadConnection()
        _state.update {
            it.copy(
                screen = AppScreen.FLEET, savedLaptops = laptops, deviceGroups = fleet.loadGroups(),
                localTailscaleActive = fleet.isLocalTailscaleActive(), hostInput = saved?.host.orEmpty(),
                portInput = saved?.port?.toString() ?: "9876", pinInput = saved?.pin.orEmpty()
            )
        }
        fleet.probeFleet(laptops)
        if (laptops.isEmpty()) scanWifiHosts()
    }

    fun updateHostInput(v: String) = _state.update { it.copy(hostInput = v, connectError = null) }
    fun updatePortInput(v: String) = _state.update { it.copy(portInput = v.filter(Char::isDigit), connectError = null) }
    fun updatePinInput(v: String) = _state.update { it.copy(pinInput = v.trim(), connectError = null) }
    fun showBanner(msg: String) = _state.update { it.copy(bannerMessage = msg, bannerSeq = it.bannerSeq + 1L) }
    fun clearBanner(expectedSeq: Long? = null) = _state.update { if (expectedSeq == null || it.bannerSeq == expectedSeq) it.copy(bannerMessage = null) else it }
    fun openQrScanner() = _state.update { it.copy(screen = AppScreen.QR_SCANNER, connectError = null) }
    fun closeQrScanner() = _state.update { it.copy(screen = AppScreen.FLEET) }

    fun setPreferredLandingTab(tab: AppScreen) {
        val valid = if (tab == AppScreen.FILES || tab == AppScreen.TERMINAL) tab else AppScreen.SCREEN_PREVIEW
        prefs.setPreferredLandingTab(valid.toLandingKey()); _state.update { it.copy(preferredLandingTab = valid) }
    }
    fun setAutoEnterPreferredMode(enabled: Boolean) { prefs.setAutoEnterPreferredMode(enabled); _state.update { it.copy(autoEnterPreferredMode = enabled) } }
    fun markGestureGuideSeen() { prefs.setHasSeenRdGestureGuide(true); _state.update { it.copy(hasSeenRdGestureGuide = true) } }
    fun selectDiscoveredAddress(ip: String, port: Int, name: String) {
        val existingPin = _state.value.savedLaptops.find { it.name.equals(name, true) || it.lanIp == ip || it.tailscaleIp == ip }?.pin
        _state.update { it.copy(hostInput = ip, portInput = port.toString(), hostName = name, pinInput = existingPin ?: it.pinInput, connectError = null) }
    }
    fun handlePairingText(raw: String) {
        val parsed = HostUrlHelper.parsePairingUri(raw) ?: run {
            _state.update { it.copy(screen = if (it.screen == AppScreen.QR_SCANNER) AppScreen.FLEET else it.screen, connectError = "Not a valid CmdLink pairing QR or link. Copy the link from cmdlink.exe.") }
            return
        }
        val candidates = fleet.candidatesForPairLink(parsed)
        _state.update { it.copy(screen = AppScreen.FLEET, hostInput = parsed.lanIp.ifBlank { parsed.tailscaleIp }, portInput = parsed.port.toString(), pinInput = parsed.pin, hostName = parsed.name, connectError = null) }
        launchSmartConnect(candidates, parsed.name, parsed.name)
    }
    fun submitQuickConnect(raw: String): Boolean {
        val clean = raw.trim(); if (clean.isEmpty()) return false
        if (clean.contains("cmdlink://", ignoreCase = true)) { handlePairingText(clean); return true }
        val (host, port) = HostUrlHelper.sanitizeHostAndPort(clean, _state.value.portInput)
        val matched = _state.value.savedLaptops.find { it.lanIp.equals(host, true) || it.tailscaleIp.equals(host, true) || it.lastHost.equals(host, true) || it.displayName.equals(clean, true) }
        if (matched != null) { connectSavedLaptop(matched, null); return true }
        _state.update { it.copy(hostInput = host, portInput = port.toString(), connectError = null) }
        if (_state.value.pinInput.length >= 4 && host.isNotEmpty()) { connect(host, port.toString(), _state.value.pinInput); return true }
        return false
    }
    fun connectSavedLaptop(laptop: SavedLaptop, targetTab: AppScreen? = null) = startSavedLaptopConnect(laptop, targetTab, inPlace = false)
    fun connectSavedLaptopInPlace(laptop: SavedLaptop, targetTab: AppScreen? = null, retryOnRestart: Int = 0) = startSavedLaptopConnect(laptop, targetTab ?: _state.value.screen, inPlace = true, retryCount = retryOnRestart)
    fun prepareRestartForWinSession() { previewJob?.cancel(); sessionFlow.stopAutoRefreshLoop(); sessionFlow.stopTelemetryLoop(); rdCtrl.close(); terminal.close(clearSessionKey = true); transfers.cancelAll() }
    fun reconnectAfterWinSessionSwitch() {
        val cur = _state.value
        val laptop = cur.activeConnection?.let { c -> fleet.findMatchingLaptop(c, cur.savedLaptops) ?: cur.activeHostStatus?.let { HostUrlHelper.toSavedLaptop(c, it) } } ?: return
        connectSavedLaptopInPlace(laptop, cur.screen, retryOnRestart = 2)
    }
    private fun startSavedLaptopConnect(laptop: SavedLaptop, targetTab: AppScreen?, inPlace: Boolean, retryCount: Int = 0) {
        previewJob?.cancel(); sessionFlow.stopAutoRefreshLoop(); sessionFlow.stopTelemetryLoop()
        rdCtrl.close(); terminal.close(clearSessionKey = true); transfers.cancelAll()
        pendingTargetTab = targetTab
        _state.update { cur ->
            cur.copy(
                screen = if (inPlace) cur.screen else AppScreen.FLEET, hostInput = laptop.primaryHost, portInput = laptop.port.toString(),
                pinInput = laptop.pin, hostName = laptop.displayName, activeSession = null, sessions = emptyList(), activeHostStatus = null,
                activePathInfo = null, activeRttMs = -1L, screenPreview = ScreenPreviewState(), windowsSessions = emptyList(), winSessionSheetOpen = false,
                hasMoreTerminalHistory = false, loadingTerminalHistory = false, historyAutoLoadPaused = false, connectError = null,
                bannerMessage = if (inPlace) "Switching to ${laptop.displayName}..." else cur.bannerMessage, bannerSeq = if (inPlace) cur.bannerSeq + 1L else cur.bannerSeq
            )
        }
        launchSmartConnect(fleet.candidatesForLaptop(laptop), laptop.name, laptop.displayName, laptop.id, retryCount)
    }
    fun scanWifiHosts() {
        if (_state.value.scanningWifi) return
        viewModelScope.launch {
            _state.update { it.copy(scanningWifi = true, connectError = null) }
            val hosts = LanDiscovery.scanWifi(timeoutMs = 1500)
            _state.update { cur ->
                val fill = cur.hostInput.isBlank() && hosts.size == 1
                cur.copy(scanningWifi = false, scanAttempted = true, discoveredHosts = hosts, hostInput = if (fill) hosts[0].ip else cur.hostInput, portInput = if (fill) hosts[0].port.toString() else cur.portInput)
            }
        }
    }

    fun connect(hostRaw: String = _state.value.hostInput, portRaw: String = _state.value.portInput, pinRaw: String = _state.value.pinInput) {
        if (hostRaw.contains("cmdlink://pair", ignoreCase = true)) { handlePairingText(hostRaw); return }
        val (host, parsedPort) = HostUrlHelper.sanitizeHostAndPort(hostRaw, portRaw)
        val pin = pinRaw.trim()
        if (host.isEmpty()) { _state.update { it.copy(connectError = "Scan QR, paste a link, or enter your PC IP.") }; return }
        if (pin.length < 4) { _state.update { it.copy(connectError = "Enter the 6-digit PIN shown on cmdlink.exe.") }; return }
        _state.update { it.copy(hostInput = host, portInput = parsedPort.toString(), connectError = null) }
        val route = if (HostUrlHelper.isTailscaleIp(host)) "tailscale" else "lan"
        launchSmartConnect(listOf(HostConnection(host, parsedPort, pin, activeRoute = route)), _state.value.hostName, host)
    }

    private fun launchSmartConnect(
        candidates: List<HostConnection>, expectedName: String, label: String, targetLaptopId: String? = null, retryCount: Int = 0
    ) {
        connectJob?.cancel()
        connectJob = viewModelScope.launch {
            _state.update { it.copy(connecting = true, connectingLabel = label, connectError = null) }
            var res = connCtrl.connectSmart(candidates, expectedName)
            var left = retryCount
            while (res is SmartConnectResult.Failed && left > 0) {
                kotlinx.coroutines.delay(950L)
                res = connCtrl.connectSmart(candidates, expectedName)
                left--
            }
            when (val r = res) {
                is SmartConnectResult.Connected -> enterConnectedState(r.connection, r.verify, r.note)
                is SmartConnectResult.Failed -> {
                    pendingTargetTab = null; pendingShareAction = null
                    val offline = DeviceRuntimeStatus(ProbeStatus.OFFLINE, "Offline", -1L, "", System.currentTimeMillis())
                    _state.update { cur ->
                        val failedInWorkspace = cur.screen != AppScreen.FLEET
                        val ids = if (!targetLaptopId.isNullOrBlank()) listOf(targetLaptopId)
                        else candidates.mapNotNull { fleet.findMatchingLaptop(it, cur.savedLaptops)?.id }.distinct()
                        val nextStatuses = if (ids.isEmpty()) cur.deviceStatuses else cur.deviceStatuses + ids.associateWith { offline }
                        cur.copy(
                            screen = if (failedInWorkspace) AppScreen.FLEET else cur.screen,
                            activeConnection = if (failedInWorkspace) null else cur.activeConnection,
                            connecting = false, connectingLabel = "", deviceStatuses = nextStatuses,
                            discoveredHosts = r.discoveredHosts.ifEmpty { cur.discoveredHosts },
                            scanAttempted = true, connectError = r.error,
                            bannerMessage = if (failedInWorkspace) r.error else cur.bannerMessage, bannerSeq = if (failedInWorkspace) cur.bannerSeq + 1L else cur.bannerSeq
                        )
                    }
                }
            }
        }
    }

    private fun enterConnectedState(confirmed: HostConnection, info: VerifyInfo, note: String?) {
        val existing = fleet.findMatchingLaptop(confirmed, _state.value.savedLaptops)
        val remotePort = if (confirmed.host == "127.0.0.1") info.port.takeIf { it in 1..65535 } ?: existing?.port ?: 9876 else confirmed.port
        prefs.saveConnection(confirmed, remotePort)
        val savedLaptop = HostUrlHelper.toSavedLaptop(confirmed, info, existing)
        val updatedLaptops = fleet.upsertDevice(savedLaptop)
        val landing = when {
            pendingTargetTab != null -> pendingTargetTab!!
            _state.value.autoEnterPreferredMode -> _state.value.preferredLandingTab
            else -> AppScreen.DEVICE_HUB
        }
        pendingTargetTab = null
        val cachedRtt = _state.value.deviceStatuses[savedLaptop.id]?.latencyMs ?: -1L
        val safeReturnScreen = if (landing == AppScreen.REMOTE_SCREEN && _state.value.remoteReturnScreen != AppScreen.SCREEN_PREVIEW) {
            AppScreen.DEVICE_HUB
        } else {
            _state.value.remoteReturnScreen
        }
        files.reset()
        terminal.setVisible(landing == AppScreen.TERMINAL)
        _state.update {
            val onlineKind = when (confirmed.activeRoute) {
                "iroh" -> ProbeStatus.ONLINE_IROH; "tailscale" -> ProbeStatus.ONLINE_TAILSCALE; else -> ProbeStatus.ONLINE_LAN
            }
            val nextStatuses = if (it.deviceStatuses[savedLaptop.id]?.status?.isOnline == true) it.deviceStatuses
            else it.deviceStatuses + (savedLaptop.id to DeviceRuntimeStatus(onlineKind, confirmed.activeRoute, cachedRtt, info.tailscaleStatus, System.currentTimeMillis()))
            it.copy(
                connecting = false, connectingLabel = "", connectError = null, savedLaptops = updatedLaptops, deviceStatuses = nextStatuses,
                hostInput = if (confirmed.host == "127.0.0.1") confirmed.altHost else confirmed.host,
                portInput = remotePort.toString(), pinInput = confirmed.pin, activeConnection = confirmed,
                activeHostStatus = info, activePathInfo = null, activeRttMs = cachedRtt,
                hostName = existing?.displayName?.ifBlank { confirmed.hostName } ?: confirmed.hostName,
                screen = landing, remoteReturnScreen = safeReturnScreen,
                screenPreview = ScreenPreviewState(), bannerMessage = note ?: it.bannerMessage, bannerSeq = if (note != null) it.bannerSeq + 1L else it.bannerSeq
            )
        }
        sessionFlow.refreshActiveTelemetry(); sessionFlow.refreshWindowsSessions(silent = true)
        sessionFlow.refreshSessions(silent = landing != AppScreen.TERMINAL)
        when (landing) {
            AppScreen.REMOTE_SCREEN -> { rdCtrl.startOrResume(confirmed, info.hostName); sessionFlow.startTelemetryLoop() }
            AppScreen.SCREEN_PREVIEW -> refreshScreenPreview(silent = false)
            AppScreen.FILES -> files.ensureLoaded()
            AppScreen.TERMINAL -> if (_state.value.autoRefreshEnabled) sessionFlow.startAutoRefreshLoop()
            else -> Unit
        }
        pendingShareAction?.let { action -> pendingShareAction = null; viewModelScope.launch { action(confirmed) } }
    }

    fun disconnectHost() {
        connectJob?.cancel(); previewJob?.cancel(); sessionFlow.stopAutoRefreshLoop(); sessionFlow.stopTelemetryLoop()
        pendingTargetTab = null; pendingShareAction = null
        rdCtrl.close(); terminal.close(clearSessionKey = true); transfers.cancelAll(); connCtrl.disconnect(); files.reset()
        prefs.clearActiveConnectionOnly()
        _state.update {
            it.copy(
                screen = AppScreen.FLEET, remoteReturnScreen = AppScreen.DEVICE_HUB, activeConnection = null,
                activeHostStatus = null, activePathInfo = null, activeRttMs = -1L, activeSession = null,
                sessions = emptyList(), screenPreview = ScreenPreviewState(), windowsSessions = emptyList(),
                winSessionSheetOpen = false, switchingWinSession = false, wsConnected = false,
                hasMoreTerminalHistory = false, loadingTerminalHistory = false, historyAutoLoadPaused = false, connecting = false
            )
        }
        fleet.probeCurrentFleet(); scanWifiHosts()
    }

    fun navigateToDeviceHub() {
        if (_state.value.activeConnection == null) return
        previewJob?.cancel(); sessionFlow.stopAutoRefreshLoop(); sessionFlow.stopTelemetryLoop()
        rdCtrl.pauseStream(); terminal.setVisible(false)
        _state.update { it.copy(screen = AppScreen.DEVICE_HUB) }
        sessionFlow.refreshActiveTelemetry(); sessionFlow.refreshSessions(silent = true)
    }

    fun navigateToScreenPreview() {
        if (_state.value.activeConnection == null) return
        sessionFlow.stopAutoRefreshLoop(); sessionFlow.stopTelemetryLoop()
        rdCtrl.pauseStream(); terminal.setVisible(false)
        _state.update { it.copy(screen = AppScreen.SCREEN_PREVIEW) }
        sessionFlow.refreshActiveTelemetry()
        refreshScreenPreview(silent = _state.value.screenPreview.bitmap != null)
    }

    fun enterRemoteControl(origin: AppScreen = AppScreen.SCREEN_PREVIEW) {
        val conn = _state.value.activeConnection ?: return
        val returnScreen = if (origin == AppScreen.SCREEN_PREVIEW) AppScreen.SCREEN_PREVIEW else AppScreen.DEVICE_HUB
        previewJob?.cancel(); sessionFlow.stopAutoRefreshLoop(); terminal.setVisible(false)
        _state.update { it.copy(screen = AppScreen.REMOTE_SCREEN, remoteReturnScreen = returnScreen) }
        rdCtrl.startOrResume(conn, _state.value.hostName)
        sessionFlow.refreshActiveTelemetry(); sessionFlow.startTelemetryLoop()
    }

    fun exitRemoteScreen() {
        if (_state.value.activeConnection == null) { disconnectHost(); return }
        sessionFlow.stopAutoRefreshLoop(); sessionFlow.stopTelemetryLoop()
        rdCtrl.pauseStream(); terminal.setVisible(false)
        val target = if (_state.value.remoteReturnScreen == AppScreen.SCREEN_PREVIEW) AppScreen.SCREEN_PREVIEW else AppScreen.DEVICE_HUB
        _state.update { it.copy(screen = target) }
        sessionFlow.refreshActiveTelemetry(); sessionFlow.refreshSessions(silent = true)
        if (target == AppScreen.SCREEN_PREVIEW) refreshScreenPreview(silent = _state.value.screenPreview.bitmap != null)
    }

    fun refreshScreenPreview(silent: Boolean = false) {
        val conn = _state.value.activeConnection ?: return
        val monitor = rdCtrl.uiState.value.activeMonitor
        previewJob?.cancel()
        previewJob = viewModelScope.launch {
            if (!silent) _state.update { it.copy(screenPreview = it.screenPreview.copy(loading = true, error = null)) }
            client.fetchScreenPreview(conn, monitor)
                .onSuccess { p ->
                    if (_state.value.activeConnection != conn) return@onSuccess
                    _state.update { cur ->
                        cur.copy(
                            screenPreview = cur.screenPreview.copy(
                                bitmap = if (p.hostState == "ok") p.bitmap ?: cur.screenPreview.bitmap else null,
                                nativeWidth = if (p.nativeWidth > 0) p.nativeWidth else cur.screenPreview.nativeWidth,
                                nativeHeight = if (p.nativeHeight > 0) p.nativeHeight else cur.screenPreview.nativeHeight,
                                monitorCount = p.monitorCount.coerceAtLeast(1), hostState = p.hostState,
                                hostDetail = p.detail, loading = false, error = null, lastUpdatedMs = System.currentTimeMillis()
                            )
                        )
                    }
                }
                .onFailure { err ->
                    if (_state.value.activeConnection != conn) return@onFailure
                    _state.update { it.copy(screenPreview = it.screenPreview.copy(loading = false, error = err.message ?: "Failed to load preview")) }
                }
        }
    }

    fun navigateToFiles() {
        if (_state.value.activeConnection == null) return
        previewJob?.cancel(); sessionFlow.stopAutoRefreshLoop(); sessionFlow.stopTelemetryLoop()
        rdCtrl.pauseStream(); terminal.setVisible(false)
        _state.update { it.copy(screen = AppScreen.FILES) }
        files.ensureLoaded()
    }

    fun openFilesAtShortcut(target: String) {
        val conn = _state.value.activeConnection ?: return
        navigateToFiles()
        viewModelScope.launch {
            if (target.endsWith(":\\") || target.contains("\\")) files.openDir(target)
            else files.resolveShortcutDir(conn, target).let { if (it.isNotBlank()) files.openDir(it) else files.ensureLoaded() }
        }
    }

    fun navigateToTerminal(openWindows: Boolean = false) {
        if (_state.value.activeConnection == null) return
        previewJob?.cancel(); sessionFlow.stopTelemetryLoop(); rdCtrl.pauseStream()
        _state.update { cur ->
            cur.copy(
                screen = AppScreen.TERMINAL,
                openWindowsSheetToken = if (openWindows && cur.activeSession != null) cur.openWindowsSheetToken + 1 else cur.openWindowsSheetToken
            )
        }
        terminal.setVisible(true)
        sessionFlow.refreshSessions(silent = _state.value.activeSession != null || _state.value.sessions.isNotEmpty())
        if (_state.value.autoRefreshEnabled && (_state.value.activeSession == null || sessionFlow.sessionsSheetOpen)) sessionFlow.startAutoRefreshLoop()
    }

    fun exitTerminalSessionToList() = sessionFlow.exitSessionToList()
    fun openTerminalSession(session: SessionInfo) { previewJob?.cancel(); sessionFlow.openSession(session) }

    fun setIncludeHidden(include: Boolean) { _state.update { it.copy(includeHidden = include) }; sessionFlow.refreshSessions(false) }

    fun toggleAutoRefresh() {
        val next = !_state.value.autoRefreshEnabled
        prefs.setAutoRefresh(next); _state.update { it.copy(autoRefreshEnabled = next) }
        if (next && _state.value.screen == AppScreen.TERMINAL && (_state.value.activeSession == null || sessionFlow.sessionsSheetOpen)) sessionFlow.startAutoRefreshLoop()
        else sessionFlow.stopAutoRefreshLoop()
    }

    fun quickLaunchShell(shell: ShellPreset) = sessionFlow.createNewSession(shell, LaunchMode.PTY, "")
    fun openTerminalInDir(dir: String, shell: ShellPreset, mode: LaunchMode) = sessionFlow.createNewSession(shell, mode, dir)
    fun uploadDocuments(uris: List<Uri>) {
        val conn = _state.value.activeConnection ?: return
        val destDir = _state.value.filesState.currentPath.ifBlank { return }
        transfers.enqueueUploads(conn, destDir, uris)
    }

    fun downloadRemoteFile(entry: FsEntry) { _state.value.activeConnection?.let { transfers.enqueueDownload(it, entry) } }

    fun shareFilesToPc(laptop: SavedLaptop?, destPreset: String, uris: List<Uri>) {
        if (uris.isEmpty()) return
        val activeConn = _state.value.activeConnection
        if (activeConn != null && (laptop == null || (laptop.irohNodeId.isNotBlank() && laptop.irohNodeId == activeConn.irohNodeId) ||
                laptop.displayName.equals(_state.value.hostName, true) || laptop.name.equals(activeConn.hostName, true))
        ) {
            viewModelScope.launch { dispatchSharedUploads(activeConn, destPreset, uris) }
        } else if (laptop != null) {
            pendingShareAction = { conn -> dispatchSharedUploads(conn, destPreset, uris) }
            connectSavedLaptop(laptop, AppScreen.FILES)
        }
    }

    private suspend fun dispatchSharedUploads(conn: HostConnection, destPreset: String, uris: List<Uri>) {
        val dir = if (destPreset == "CURRENT" && _state.value.filesState.currentPath.isNotBlank()) _state.value.filesState.currentPath
        else files.resolveShortcutDir(conn, destPreset)
        if (dir.isBlank()) { showBanner("Could not resolve destination folder on PC"); return }
        navigateToFiles(); files.openDir(dir); transfers.enqueueUploads(conn, dir, uris); transfers.expandTray()
    }

    fun reconnectActiveTerminal() = _state.value.activeSession?.let { sessionFlow.openSession(it) } ?: Unit
    fun toggleTheme() { val n = !_state.value.darkTheme; prefs.setDarkTheme(n); _state.update { it.copy(darkTheme = n) }; terminal.requestReRender(n) }
    fun adjustFontSize(delta: Float) = (_state.value.fontSp + delta).coerceIn(9.5f, 18.0f).let { n -> prefs.setTerminalFontSp(n); _state.update { it.copy(fontSp = n) } }
    fun toggleWordWrap() = (!_state.value.wordWrap).let { n -> prefs.setWordWrap(n); _state.update { it.copy(wordWrap = n) } }
    fun toggleAutoScroll() = (!_state.value.autoScroll).let { n -> prefs.setAutoScroll(n); _state.update { it.copy(autoScroll = n) } }
    fun toggleDirectKeyMode() = _state.update { it.copy(directKeyMode = !it.directKeyMode) }
    fun addSnippet(cmd: String) = prefs.addSnippet(_state.value.snippets, cmd)?.let { next -> _state.update { it.copy(snippets = next, bannerMessage = "Saved snippet: ${cmd.trim()}", bannerSeq = it.bannerSeq + 1L) } }
    fun removeSnippet(cmd: String) = _state.update { it.copy(snippets = prefs.removeSnippet(it.snippets, cmd)) }

    fun onAppBackgrounded() {
        wasBackgrounded = true; previewJob?.cancel(); rdCtrl.pauseStream(); sessionFlow.stopAutoRefreshLoop(); sessionFlow.stopTelemetryLoop(); fleet.cancelProbe()
    }

    fun onAppForegrounded() {
        if (!wasBackgrounded) return
        wasBackgrounded = false
        val cur = _state.value
        if (cur.activeConnection != null) {
            if (cur.activeSession != null && !cur.wsConnected && cur.sessionAlive) sessionFlow.openSession(cur.activeSession)
            when (cur.screen) {
                AppScreen.REMOTE_SCREEN -> { rdCtrl.resumeStream(); sessionFlow.refreshActiveTelemetry(); sessionFlow.startTelemetryLoop() }
                AppScreen.SCREEN_PREVIEW -> { sessionFlow.refreshActiveTelemetry(); refreshScreenPreview(silent = cur.screenPreview.bitmap != null) }
                AppScreen.TERMINAL -> if (cur.autoRefreshEnabled && (cur.activeSession == null || sessionFlow.sessionsSheetOpen)) {
                    sessionFlow.refreshSessions(true); sessionFlow.startAutoRefreshLoop()
                }
                else -> Unit
            }
        } else if (cur.screen == AppScreen.FLEET && cur.savedLaptops.isNotEmpty()) fleet.probeFleet(cur.savedLaptops)
    }

    override fun onCleared() {
        connectJob?.cancel(); previewJob?.cancel(); fleet.cancelProbe(); sessionFlow.stopAutoRefreshLoop(); sessionFlow.stopTelemetryLoop()
        rdCtrl.release(); terminal.close(clearSessionKey = true); transfers.cancelAll(); connCtrl.disconnect(); super.onCleared()
    }
}
