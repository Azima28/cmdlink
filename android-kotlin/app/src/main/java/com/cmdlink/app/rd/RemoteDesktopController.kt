package com.cmdlink.app.rd

import android.content.Context
import android.os.Build
import android.os.SystemClock
import android.util.DisplayMetrics
import android.view.Surface
import android.view.WindowManager
import com.cmdlink.app.data.HostConnection
import com.cmdlink.app.data.IrohBridge
import com.cmdlink.app.data.PrefsStore
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import java.util.concurrent.atomic.AtomicLong
import kotlin.math.abs
import kotlin.math.roundToInt

class RemoteDesktopController(
    context: Context,
    private val scope: CoroutineScope,
    private val onBanner: (String) -> Unit
) {
    private val appContext = context.applicationContext ?: context
    private val prefs = PrefsStore(appContext)
    private val decoder = RdVideoDecoder()
    private val audioPlayer = RdAudioPlayer()
    private val _uiState = MutableStateFlow(RdUiState(autoSizeVirtualDisplay = prefs.autoSizeVirtualDisplay()))
    val uiState: StateFlow<RdUiState> = _uiState.asStateFlow()

    private val deviceBridge = RdDeviceBridge(appContext) { text ->
        val st = _uiState.value
        if (st.connected && st.clipboardSyncEnabled && !st.consentPending && st.consentDeniedReason == null) {
            sendCtrl(RdProtocol.buildClipboardSetJson(text))
        }
    }

    private lateinit var transport: RdTransportClient
    private val cursorTracker: RdCursorTracker = RdCursorTracker(
        scope = scope,
        getActiveMonitor = { _uiState.value.activeMonitor },
        onSendInput = { pkt -> transport.sendInput(pkt) },
        onFirstHostCursor = { nx, ny -> handleFirstHostCursor(nx, ny) }
    )
    val cursorState: StateFlow<CursorOverlayState> = cursorTracker.cursorState

    private val _clickRipple = MutableStateFlow<ClickRippleEvent?>(null)
    val clickRipple: StateFlow<ClickRippleEvent?> = _clickRipple.asStateFlow()
    private val rippleSeq = AtomicLong(0L)

    private var activeConn: HostConnection? = null
    private var telemetryJob: Job? = null
    private var autoPanJob: Job? = null
    private var displayConfigJob: Job? = null
    @Volatile private var autoPanTargetX = 0f
    @Volatile private var autoPanTargetY = 0f
    @Volatile private var viewW = 0
    @Volatile private var viewH = 0
    @Volatile private var phoneDpi = 160
    @Volatile private var viewportMetricsSet = false
    @Volatile private var lastSentViewW = 0
    @Volatile private var lastSentViewH = 0
    @Volatile private var lastSentPhoneDpi = 0
    @Volatile private var lastPresetSentPortrait = false
    @Volatile private var lastDecoderVideoW = 0
    @Volatile private var lastDecoderVideoH = 0
    @Volatile private var stageBoxW = 1080f
    @Volatile private var stageBoxH = 1920f
    @Volatile private var stageBaseW = 1080f
    @Volatile private var stageBaseH = 1920f
    @Volatile var topSafeInsetPx: Float = 0f; private set
    @Volatile var bottomKeyboardInsetPx: Float = 0f; private set
    @Volatile private var initialFramingPending = true
    @Volatile private var initialFrameShownAtMs = 0L
    @Volatile private var userInteractedSinceConnect = false

    init {
        refreshRealWindowMetrics()
        decoder.onRequestPli = { sendCtrl(RdProtocol.buildPliJson()) }
        decoder.onVideoResolutionChanged = { w, h ->
            val prevW = lastDecoderVideoW; val prevH = lastDecoderVideoH
            val flipped = prevW > 0 && prevH > 0 && ((prevH > prevW) != (h > w))
            lastDecoderVideoW = w; lastDecoderVideoH = h
            _uiState.update { cur ->
                if (flipped) cur.copy(videoWidth = w, videoHeight = h, zoom = 1.0f, panX = 0f, panY = 0f)
                else cur.copy(videoWidth = w, videoHeight = h)
            }
            if (flipped) { autoPanJob?.cancel(); initialFramingPending = true; userInteractedSinceConnect = false }
            maybeApplyInitialFraming()
        }
        decoder.onFrameReceived = {
            if (_uiState.value.consentPending) {
                _uiState.update { it.copy(consentPending = false, consentDeniedReason = null) }
                ensureAudioPlayback()
            }
            maybeApplyInitialFraming()
        }
        transport = RdTransportClient(
            scope = scope, decoder = decoder, audioPlayer = audioPlayer, cursorTracker = cursorTracker,
            getState = { _uiState.value }, updateState = { fn -> _uiState.update(fn) },
            onConnectedReady = {
                val cur = _uiState.value
                if (!viewportMetricsSet) refreshRealWindowMetrics()
                val sw = viewW; val sh = viewH; val sdpi = phoneDpi
                lastSentViewW = sw; lastSentViewH = sh; lastSentPhoneDpi = sdpi
                lastPresetSentPortrait = sh > sw && sw > 0
                sendCtrl(RdProtocol.buildStartJson(cur.activeMonitor, cur.preset, cur.autoSizeVirtualDisplay, sw, sh, sdpi))
                sendCtrl(RdProtocol.buildAudioJson(cur.audioEnabled))
                deviceBridge.setClipboardListenerActive(cur.clipboardSyncEnabled)
                ensureAudioPlayback(); startTelemetryLoop()
            },
            onEnsureAudio = ::ensureAudioPlayback, onCtrlJson = ::handleCtrlJson
        )
    }

    private fun refreshRealWindowMetrics() {
        val wm = appContext.getSystemService(Context.WINDOW_SERVICE) as? WindowManager
        val dm = appContext.resources.displayMetrics
        val cfgDpi = appContext.resources.configuration.densityDpi.takeIf { it > 0 } ?: dm.densityDpi.coerceAtLeast(160)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && wm != null) {
            val b = wm.maximumWindowMetrics.bounds
            if (b.width() > 0 && b.height() > 0) { viewW = b.width(); viewH = b.height(); phoneDpi = cfgDpi; return }
        } else if (wm != null) {
            val realDm = DisplayMetrics()
            @Suppress("DEPRECATION") wm.defaultDisplay?.getRealMetrics(realDm)
            if (realDm.widthPixels > 0 && realDm.heightPixels > 0) {
                viewW = realDm.widthPixels; viewH = realDm.heightPixels
                phoneDpi = realDm.densityDpi.takeIf { it > 0 } ?: cfgDpi; return
            }
        }
        viewW = dm.widthPixels.coerceAtLeast(320); viewH = dm.heightPixels.coerceAtLeast(320); phoneDpi = cfgDpi
    }

    fun startOrResume(conn: HostConnection, hostName: String = "") {
        val st = _uiState.value
        val sameConn = activeConn?.let { it.host == conn.host && it.port == conn.port && it.irohNodeId == conn.irohNodeId && it.activeRoute == conn.activeRoute } == true
        if (sameConn && transport.hasActiveTransport() && (st.connected || st.connecting)) { if (st.connected && st.isPaused) resumeStream(); return }
        connect(conn, hostName)
    }

    fun retryConnect() { activeConn?.let { connect(it, _uiState.value.hostName) } }

    private fun connect(conn: HostConnection, hostName: String) {
        closeSessionStateOnly(); activeConn = conn; cursorTracker.reset()
        if (!viewportMetricsSet) refreshRealWindowMetrics()
        initialFramingPending = true; initialFrameShownAtMs = 0L; userInteractedSinceConnect = false
        val metered = deviceBridge.isNetworkMetered()
        val displayHost = hostName.ifBlank { conn.hostName.ifBlank { conn.host.ifBlank { "PC" } } }
        _uiState.update {
            it.copy(
                connected = false, connecting = true, error = null, hostName = displayHost, hostState = "ok",
                hostStateDetail = "", activePath = conn.activeRoute, isPaused = false, dragHoldActive = false,
                zoom = 1.0f, panX = 0f, panY = 0f, audioEnabled = !metered, isMeteredNetwork = metered,
                privacyScreenEnabled = false, privacyScreenSupported = true, virtualDisplayActive = false,
                virtualDisplayWidth = 0, virtualDisplayHeight = 0, virtualDisplayHint = "",
                consentPending = false, consentTimeoutSec = 30, consentDeniedReason = null
            )
        }
        transport.connect(conn)
    }

    private fun startTelemetryLoop() {
        telemetryJob?.cancel()
        telemetryJob = scope.launch(Dispatchers.IO) {
            while (isActive && _uiState.value.connected) {
                delay(500L); val st = _uiState.value; if (!st.connected || st.isPaused) continue
                val decMs = decoder.emaDecodeMs.roundToInt(); val drops = decoder.droppedFrames
                _uiState.update { it.copy(decodeMs = decMs, droppedFrames = drops) }
                sendCtrl(RdProtocol.buildTelemetryJson(decMs, drops, decoder.queueDepth, deviceBridge.readThermalLevel(), viewW, viewH, st.zoom))
            }
        }
    }

    fun pauseStream() {
        audioPlayer.stop(); val st = _uiState.value; if (!st.connected || st.isPaused) return
        if (st.dragHoldActive) setDragHold(false)
        _uiState.update { it.copy(isPaused = true) }; decoder.onStreamPaused(); sendCtrl(RdProtocol.buildPauseJson())
    }

    fun resumeStream() {
        val st = _uiState.value
        if (!st.connected) { activeConn?.let { connect(it, st.hostName) }; return }
        if (!st.isPaused) return
        transport.drainOutgoing(); decoder.onStreamResumed(); _uiState.update { it.copy(isPaused = false) }
        sendCtrl(RdProtocol.buildResumeJson()); sendCtrl(RdProtocol.buildPliJson()); sendCtrl(RdProtocol.buildAudioJson(st.audioEnabled))
        ensureAudioPlayback()
    }

    fun close() = disconnect()

    fun disconnect() {
        autoPanJob?.cancel()
        if (_uiState.value.dragHoldActive) setDragHold(false)
        if (_uiState.value.connected) sendCtrl(RdProtocol.buildPauseJson())
        activeConn = null; closeSessionStateOnly(); viewportMetricsSet = false; refreshRealWindowMetrics()
        cursorTracker.reset(); _clickRipple.value = null
        _uiState.update { cur ->
            RdUiState(
                cursorMode = cur.cursorMode, portraitDeckEnabled = cur.portraitDeckEnabled, preset = cur.preset,
                scaleMode = cur.scaleMode, orientationPref = cur.orientationPref,
                clipboardSyncEnabled = cur.clipboardSyncEnabled, autoSizeVirtualDisplay = cur.autoSizeVirtualDisplay
            )
        }
    }

    fun release() { disconnect(); deviceBridge.release(); audioPlayer.release(); decoder.release() }

    private fun closeSessionStateOnly() {
        deviceBridge.setClipboardListenerActive(false)
        telemetryJob?.cancel(); telemetryJob = null; autoPanJob?.cancel(); autoPanJob = null; displayConfigJob?.cancel(); displayConfigJob = null
        lastDecoderVideoW = 0; lastDecoderVideoH = 0; lastSentViewW = 0; lastSentViewH = 0; lastSentPhoneDpi = 0
        transport.closeTransportOnly()
    }

    fun attachSurface(surface: Surface) = decoder.attachSurface(surface)
    fun detachSurfaceBlocking(surface: Surface) = decoder.detachSurfaceBlocking(surface)
    fun updateViewportSize(wPx: Int, hPx: Int) { if (!viewportMetricsSet && viewW <= 0 && wPx > 0 && hPx > 0) { viewW = wPx; viewH = hPx } }

    fun updateViewportMetrics(wPx: Int, hPx: Int, dpi: Int) {
        val nw = wPx.coerceAtLeast(1); val nh = hPx.coerceAtLeast(1); val nd = if (dpi > 0) dpi else phoneDpi
        val nextPortrait = nh > nw
        val changed = nw != viewW || nh != viewH || nd != phoneDpi
        val differsFromSent = nw != lastSentViewW || nh != lastSentViewH || nd != lastSentPhoneDpi || nextPortrait != lastPresetSentPortrait
        viewportMetricsSet = true; viewW = nw; viewH = nh; phoneDpi = nd
        val cur = _uiState.value
        if ((changed || differsFromSent) && cur.connected) {
            if ((cur.autoSizeVirtualDisplay && differsFromSent) || nextPortrait != lastPresetSentPortrait) scheduleDisplayConfigSend()
            else displayConfigJob?.cancel()
        }
    }

    fun toggleAutoSizeVirtualDisplay() = setAutoSizeVirtualDisplay(!_uiState.value.autoSizeVirtualDisplay)

    fun setAutoSizeVirtualDisplay(enabled: Boolean) {
        prefs.setAutoSizeVirtualDisplay(enabled)
        val changed = _uiState.value.autoSizeVirtualDisplay != enabled
        _uiState.update { it.copy(autoSizeVirtualDisplay = enabled) }
        if (changed && _uiState.value.connected) { displayConfigJob?.cancel(); sendDisplayConfigNow() }
    }

    private fun scheduleDisplayConfigSend() {
        displayConfigJob?.cancel()
        displayConfigJob = scope.launch { delay(180L); if (_uiState.value.connected) sendDisplayConfigNow() }
    }

    private fun sendDisplayConfigNow() {
        val cur = _uiState.value; val isPortraitView = viewH > viewW && viewW > 0
        if (isPortraitView != lastPresetSentPortrait) {
            lastPresetSentPortrait = isPortraitView
            sendCtrl(RdProtocol.buildPresetJson(cur.preset, cur.activeMonitor, isPortraitView))
        }
        lastSentViewW = viewW; lastSentViewH = viewH; lastSentPhoneDpi = phoneDpi
        sendCtrl(RdProtocol.buildDisplayConfigJson(cur.autoSizeVirtualDisplay, viewW, viewH, phoneDpi))
    }

    fun updateStageMetrics(boxW: Float, boxH: Float, baseW: Float, baseH: Float) {
        if (boxW > 1f && boxH > 1f) { stageBoxW = boxW; stageBoxH = boxH }
        if (baseW > 1f && baseH > 1f) { stageBaseW = baseW; stageBaseH = baseH }
        reclampPanToStage(); maybeApplyInitialFraming()
    }

    fun setTopSafeInsetPx(topPx: Float) {
        val safeTop = topPx.coerceAtLeast(0f); if (abs(safeTop - topSafeInsetPx) < 1f) return
        topSafeInsetPx = safeTop; reclampPanToStage()
    }

    fun setBottomKeyboardInsetPx(bottomPx: Float) {
        val safeBottom = bottomPx.coerceAtLeast(0f); val prev = bottomKeyboardInsetPx
        if (abs(safeBottom - prev) < 1f) return
        bottomKeyboardInsetPx = safeBottom; reclampPanToStage()
        if (safeBottom > prev + 4f && cursorState.value.visible) {
            val (nx, ny) = cursorTracker.currentPosition(); autoPanForCursor(nx, ny, stageBoxW, stageBoxH, stageBaseW, stageBaseH)
        }
    }

    fun currentCursorNorm(): Pair<Int, Int> = cursorTracker.currentPosition()

    fun moveCursorRelative(dxNorm: Int, dyNorm: Int, autoPan: Boolean = true) {
        userInteractedSinceConnect = true; initialFramingPending = false; cursorTracker.moveRelative(dxNorm, dyNorm)
        if (autoPan) { val (nx, ny) = cursorTracker.currentPosition(); autoPanForCursor(nx, ny, stageBoxW, stageBoxH, stageBaseW, stageBaseH) }
    }

    fun moveCursorAbsolute(normX: Int, normY: Int) {
        userInteractedSinceConnect = true; initialFramingPending = false; cursorTracker.moveAbsolute(normX, normY)
    }

    fun emitClickRipple(normX: Int, normY: Int, isRightClick: Boolean) {
        _clickRipple.value = ClickRippleEvent(rippleSeq.incrementAndGet(), normX.coerceIn(0, 65535), normY.coerceIn(0, 65535), isRightClick)
    }

    fun sendMouseButton(button: Int, action: Int, normX: Int = cursorTracker.currentPosition().first, normY: Int = cursorTracker.currentPosition().second) {
        cursorTracker.flushPendingMoveNow(); val (nx, ny) = cursorTracker.snapPosition(normX, normY)
        sendInput(RdProtocol.encodeMouseButton(_uiState.value.activeMonitor, nx, ny, button, action))
    }

    fun setDragHold(active: Boolean) {
        if (_uiState.value.dragHoldActive == active) return
        _uiState.update { it.copy(dragHoldActive = active) }
        sendMouseButton(RdProtocol.BTN_LEFT, if (active) RdProtocol.ACT_DOWN else RdProtocol.ACT_UP)
    }

    fun sendWheel(dx: Int, dy: Int, normX: Int = cursorTracker.currentPosition().first, normY: Int = cursorTracker.currentPosition().second) {
        cursorTracker.flushPendingMoveNow(); sendInput(RdProtocol.encodeMouseWheel(_uiState.value.activeMonitor, normX, normY, dx, dy))
    }

    fun sendKey(key: String, ctrl: Boolean = false, alt: Boolean = false, shift: Boolean = false, win: Boolean = false, action: Int = RdProtocol.KEY_PRESS) =
        sendInput(RdProtocol.encodeKey(action, ctrl, alt, shift, win, key))

    fun sendText(text: String) { if (text.isNotEmpty()) sendInput(RdProtocol.encodeText(text)) }

    fun setPreset(preset: RdPreset) {
        val mon = _uiState.value.activeMonitor; val isPortraitView = viewH > viewW && viewW > 0
        lastPresetSentPortrait = isPortraitView; _uiState.update { it.copy(preset = preset) }
        sendCtrl(RdProtocol.buildPresetJson(preset, mon, isPortraitView)); onBanner("Quality: ${preset.label}")
    }

    fun setScaleMode(mode: RdScaleMode) {
        autoPanJob?.cancel()
        _uiState.update { cur ->
            val (px, py) = RdStageMath.computeModeSwitchPan(stageBoxW, stageBoxH, cur, mode, cursorTracker.cursorState.value, topSafeInsetPx, bottomKeyboardInsetPx)
            cur.copy(scaleMode = mode, panX = px, panY = py)
        }
    }

    fun setOrientationPref(pref: RdOrientationPref) { _uiState.update { it.copy(orientationPref = pref) } }

    fun cycleOrientationPref() {
        val entries = RdOrientationPref.entries
        _uiState.update { cur -> cur.copy(orientationPref = entries[(entries.indexOf(cur.orientationPref) + 1) % entries.size]) }
        onBanner("Orientation: ${_uiState.value.orientationPref.label}")
    }

    fun selectMonitor(monitorId: Int) {
        val isPortraitView = viewH > viewW && viewW > 0; lastPresetSentPortrait = isPortraitView; displayConfigJob?.cancel()
        _uiState.update { cur ->
            val sel = cur.monitors.firstOrNull { it.id == monitorId }
            val isPhysical = sel == null || !sel.isVirtual
            cur.copy(activeMonitor = monitorId, autoSizeVirtualDisplay = if (isPhysical) false else cur.autoSizeVirtualDisplay)
        }
        decoder.onStreamResumed(); sendCtrl(RdProtocol.buildPresetJson(_uiState.value.preset, monitorId, isPortraitView)); sendCtrl(RdProtocol.buildPliJson())
    }

    fun setCursorMode(mode: RdCursorMode) = _uiState.update { it.copy(cursorMode = mode) }
    fun toggleCursorMode() = _uiState.update { it.copy(cursorMode = if (it.cursorMode == RdCursorMode.TRACKPAD) RdCursorMode.DIRECT_TOUCH else RdCursorMode.TRACKPAD) }
    fun setPortraitDeckEnabled(enabled: Boolean) = _uiState.update { it.copy(portraitDeckEnabled = enabled) }
    fun setKeyboardOpen(open: Boolean) { _uiState.update { it.copy(keyboardOpen = open) }; if (!open) setBottomKeyboardInsetPx(0f) }

    fun resetZoomPan() {
        userInteractedSinceConnect = true; initialFramingPending = false; autoPanJob?.cancel()
        _uiState.update { it.copy(zoom = 1.0f, panX = 0f, panY = 0f) }
    }

    fun setZoomPan(zoom: Float, panX: Float, panY: Float) = updateZoomPan(zoom, panX, panY)

    fun updateZoomPan(zoom: Float, panX: Float, panY: Float) {
        userInteractedSinceConnect = true; initialFramingPending = false; autoPanJob?.cancel()
        _uiState.update { cur ->
            val (z, px, py) = RdStageMath.clampStateZoomPan(stageBoxW, stageBoxH, cur, zoom, panX, panY, topSafeInsetPx, bottomKeyboardInsetPx)
            cur.copy(zoom = z, panX = px, panY = py)
        }
    }

    fun autoPanForCursor(normX: Int, normY: Int, boxW: Float = stageBoxW, boxH: Float = stageBoxH, baseW: Float = stageBaseW, baseH: Float = stageBaseH) {
        val st = _uiState.value
        val curGeom = RdStageMath.computeStageGeometry(boxW, boxH, st.videoWidth, st.videoHeight, st.scaleMode, st.zoom, st.panX, st.panY, topSafeInsetPx, bottomKeyboardInsetPx)
        val (tx, ty) = RdStageMath.computeAutoPanTarget(normX, normY, curGeom) ?: return
        if (abs(tx - st.panX) <= 32f && abs(ty - st.panY) <= 32f) {
            autoPanJob?.cancel()
            _uiState.update { cur ->
                val (_, px, py) = RdStageMath.clampStateZoomPan(boxW, boxH, cur, cur.zoom, tx, ty, topSafeInsetPx, bottomKeyboardInsetPx)
                cur.copy(panX = px, panY = py)
            }
            return
        }
        autoPanTargetX = tx; autoPanTargetY = ty; if (autoPanJob?.isActive == true) return
        autoPanJob = scope.launch {
            repeat(14) {
                val cur = _uiState.value; val rx = autoPanTargetX - cur.panX; val ry = autoPanTargetY - cur.panY
                val nextX = if (abs(rx) < 0.8f) autoPanTargetX else cur.panX + rx * 0.34f
                val nextY = if (abs(ry) < 0.8f) autoPanTargetY else cur.panY + ry * 0.34f
                _uiState.update { s ->
                    val (_, px, py) = RdStageMath.clampStateZoomPan(stageBoxW, stageBoxH, s, s.zoom, nextX, nextY, topSafeInsetPx, bottomKeyboardInsetPx)
                    s.copy(panX = px, panY = py)
                }
                if (abs(rx) < 0.8f && abs(ry) < 0.8f) return@launch; delay(16L)
            }
        }
    }

    private fun reclampPanToStage() {
        _uiState.update { cur ->
            val (_, px, py) = RdStageMath.clampStateZoomPan(stageBoxW, stageBoxH, cur, cur.zoom, cur.panX, cur.panY, topSafeInsetPx, bottomKeyboardInsetPx)
            if (px == cur.panX && py == cur.panY) cur else cur.copy(panX = px, panY = py)
        }
    }

    private fun maybeApplyInitialFraming() {
        if (!initialFramingPending || userInteractedSinceConnect) return
        val cur = _uiState.value; if (cur.videoWidth <= 0 || cur.videoHeight <= 0 || stageBoxW <= 1f || stageBoxH <= 1f || cur.zoom > 1.02f) return
        initialFramingPending = false; initialFrameShownAtMs = SystemClock.uptimeMillis()
        val c = cursorTracker.cursorState.value
        val (fx, fy) = RdStageMath.computePortraitInitialFraming(stageBoxW, stageBoxH, cur, c, topSafeInsetPx, bottomKeyboardInsetPx) ?: return
        _uiState.update { s -> s.copy(panX = fx, panY = fy) }
        if (!c.hasHostCursor) {
            val fg = RdStageMath.computeStageGeometry(stageBoxW, stageBoxH, cur.videoWidth, cur.videoHeight, cur.scaleMode, cur.zoom, fx, fy, topSafeInsetPx, bottomKeyboardInsetPx)
            val (cx, cy) = RdStageMath.mapTouchToNorm(stageBoxW * 0.5f, stageBoxH * 0.5f, fg); cursorTracker.seedInitialPositionIfUnset(cx, cy)
        }
    }

    private fun handleFirstHostCursor(nx: Int, ny: Int) {
        if (userInteractedSinceConnect) return
        val now = SystemClock.uptimeMillis(); if (initialFrameShownAtMs > 0L && now - initialFrameShownAtMs > 700L) return
        val (fx, fy) = RdStageMath.computePortraitInitialFraming(
            stageBoxW, stageBoxH, _uiState.value, cursorTracker.cursorState.value.copy(x = nx, y = ny, visible = true, hasHostCursor = true), topSafeInsetPx, bottomKeyboardInsetPx
        ) ?: return
        _uiState.update { s -> s.copy(panX = fx, panY = fy) }
    }

    fun toggleAudio() {
        var nextEnabled = false; _uiState.update { cur -> nextEnabled = !cur.audioEnabled; cur.copy(audioEnabled = nextEnabled) }
        sendCtrl(RdProtocol.buildAudioJson(nextEnabled)); ensureAudioPlayback()
    }

    fun toggleClipboardSync() {
        var nextEnabled = true; var isConnected = false
        _uiState.update { cur -> nextEnabled = !cur.clipboardSyncEnabled; isConnected = cur.connected; cur.copy(clipboardSyncEnabled = nextEnabled) }
        deviceBridge.setClipboardListenerActive(isConnected && nextEnabled)
    }

    fun sendClipboardToPc(text: String) {
        if (text.isEmpty()) { onBanner("Phone clipboard is empty"); return }
        deviceBridge.markSentToPc(text); sendCtrl(RdProtocol.buildClipboardSetJson(text)); onBanner("Sent phone clipboard to PC")
    }

    fun pastePhoneClipboardToPc(): Boolean = deviceBridge.readPlainText().also(::sendClipboardToPc).isNotEmpty()

    fun togglePrivacyScreen() {
        val cur = _uiState.value
        if (!cur.privacyScreenSupported) { onBanner("Privacy curtain is not supported on this PC"); return }
        val next = !cur.privacyScreenEnabled; _uiState.update { it.copy(privacyScreenEnabled = next) }
        sendCtrl(RdProtocol.buildPrivacyScreenJson(next))
    }

    fun sendCtrlAltDel() = sendCtrl(RdProtocol.buildSasJson())

    private fun ensureAudioPlayback() {
        val st = _uiState.value
        if (!st.connected || st.isPaused || !st.audioEnabled || st.consentPending || st.consentDeniedReason != null) { audioPlayer.stop(); return }
        val h = transport.irohHandle
        if (IrohBridge.isValidRdHandle(h)) audioPlayer.startIroh(h) else if (transport.ws != null) audioPlayer.startDirect() else audioPlayer.stop()
    }

    private fun handleCtrlJson(raw: String) {
        val decMs = decoder.emaDecodeMs.roundToInt(); val drops = decoder.droppedFrames
        var clipboardUpdate: String? = null; var vdBanner: String? = null
        var stopAudio = false; var resumeAudio = false; var privacyUnsupported = false; var disableAutoSizePref = false
        _uiState.update { cur ->
            val res = RdProtocol.parseServerCtrlEvent(raw, cur, decMs, drops)
            clipboardUpdate = res.clipboardText; stopAudio = res.consentPendingNow || res.consentDeniedNow
            resumeAudio = cur.consentPending && !res.state.consentPending && res.state.consentDeniedReason == null
            privacyUnsupported = cur.privacyScreenEnabled && !res.state.privacyScreenSupported
            disableAutoSizePref = res.disableAutoSizePref; vdBanner = res.virtualDisplayBanner
            res.state
        }
        if (disableAutoSizePref) prefs.setAutoSizeVirtualDisplay(false)
        if (stopAudio) audioPlayer.stop() else if (resumeAudio) ensureAudioPlayback()
        if (privacyUnsupported) onBanner("Privacy curtain is not supported on this PC")
        vdBanner?.let(onBanner)
        val clip = clipboardUpdate
        if (clip != null && _uiState.value.clipboardSyncEnabled && deviceBridge.writeFromRemote(clip)) onBanner("PC clipboard synced to phone")
    }

    private fun sendCtrl(json: String) = transport.sendCtrl(json)
    private fun sendInput(packet: ByteArray) = transport.sendInput(packet)
}
