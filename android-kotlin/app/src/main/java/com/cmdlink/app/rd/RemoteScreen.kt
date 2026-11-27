package com.cmdlink.app.rd

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.content.pm.ActivityInfo
import android.content.res.Configuration
import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.zIndex
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import com.cmdlink.app.data.DeviceRuntimeStatus
import com.cmdlink.app.data.HostConnection
import com.cmdlink.app.data.SavedLaptop
import com.cmdlink.app.data.SessionInfo
import com.cmdlink.app.data.ShellPreset
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

@Composable
fun RemoteScreen(
    rdCtrl: RemoteDesktopController,
    rdState: RdUiState,
    savedLaptops: List<SavedLaptop>,
    deviceStatuses: Map<String, DeviceRuntimeStatus>,
    activeConnection: HostConnection?,
    sessions: List<SessionInfo>,
    loadingSessions: Boolean,
    creatingSession: Boolean,
    hasSeenGestureGuide: Boolean,
    onMarkGestureGuideSeen: () -> Unit,
    onExitRemoteScreen: () -> Unit,
    onOpenHub: () -> Unit,
    onOpenFiles: () -> Unit,
    onOpenTerminal: () -> Unit,
    onProbeDevices: () -> Unit,
    onSwitchDevice: (SavedLaptop) -> Unit,
    onRefreshTerminals: () -> Unit,
    onOpenTerminalSession: (SessionInfo) -> Unit,
    onQuickLaunchTerminal: (ShellPreset) -> Unit,
    onToggleTheme: () -> Unit,
    windowsUserLabel: String = "",
    onSwitchWindowsUser: () -> Unit = {},
    modifier: Modifier = Modifier
) {
    val clipboard = LocalClipboardManager.current
    val uiScope = rememberCoroutineScope()
    val context = LocalContext.current
    val view = LocalView.current
    val activity = remember(context) { context.findActivity() }

    var activePanel by remember { mutableStateOf(IslandPanel.NONE) }
    var windowsTab by remember { mutableStateOf(IslandWindowsTab.DEVICES) }
    var manualGuideOpen by remember { mutableStateOf(false) }
    var autoGuideShown by remember { mutableStateOf(false) }
    var topSafeInsetPx by remember { mutableFloatStateOf(0f) }
    var bottomKeyboardInsetPx by remember { mutableFloatStateOf(0f) }

    val showFirstTimeGuide = !hasSeenGestureGuide && !autoGuideShown &&
        rdState.connected && !rdState.consentPending && rdState.videoHeight > 0

    BackHandler(enabled = true) {
        when {
            showFirstTimeGuide -> { autoGuideShown = true; onMarkGestureGuideSeen() }
            manualGuideOpen -> manualGuideOpen = false
            rdState.keyboardOpen -> rdCtrl.setKeyboardOpen(false)
            activePanel != IslandPanel.NONE -> activePanel = IslandPanel.NONE
            else -> onExitRemoteScreen()
        }
    }

    LaunchedEffect(activePanel, windowsTab) {
        if (activePanel == IslandPanel.WINDOWS) {
            if (windowsTab == IslandWindowsTab.TERMINAL) onRefreshTerminals()
            else if (deviceStatuses.isEmpty()) onProbeDevices()
        }
    }

    LaunchedEffect(activity, rdState.orientationPref) {
        activity?.requestedOrientation = when (rdState.orientationPref) {
            RdOrientationPref.AUTO -> ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
            RdOrientationPref.LANDSCAPE -> ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
            RdOrientationPref.PORTRAIT -> ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT
        }
    }
    DisposableEffect(activity) {
        onDispose { activity?.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED }
    }

    val sendClipboardFromPhone: () -> Boolean = {
        val text = clipboard.getText()?.text
        if (!text.isNullOrEmpty()) {
            rdCtrl.sendClipboardToPc(text)
            true
        } else {
            rdCtrl.pastePhoneClipboardToPc()
        }
    }
    val pasteOrCtrlV: () -> Unit = {
        val text = clipboard.getText()?.text
        if (!text.isNullOrEmpty()) {
            rdCtrl.sendClipboardToPc(text)
            uiScope.launch { delay(40L); rdCtrl.sendKey("v", ctrl = true) }
        } else {
            rdCtrl.sendKey("v", ctrl = true)
        }
    }

    BoxWithConstraints(modifier = modifier.fillMaxSize().background(Color.Black)) {
        val density = LocalDensity.current
        val config = LocalConfiguration.current
        val imeBottomPx = WindowInsets.ime.getBottom(density)
        val rawW = constraints.maxWidth
        val rawH = constraints.maxHeight
        val densityDpi = config.densityDpi
        val isConfigPortrait = config.orientation == Configuration.ORIENTATION_PORTRAIT
        var lastOrientation by remember { mutableIntStateOf(config.orientation) }
        var pendingOrientationResize by remember { mutableStateOf(false) }
        if (config.orientation != lastOrientation) {
            lastOrientation = config.orientation
            pendingOrientationResize = true
        }
        var stablePreImeW by remember { mutableIntStateOf(rawW) }
        var stablePreImeH by remember { mutableIntStateOf(rawH) }
        if (rawW > 0 && rawH > 0) {
            if (imeBottomPx == 0 && !rdState.keyboardOpen) {
                stablePreImeW = rawW
                stablePreImeH = rawH
                pendingOrientationResize = false
            } else if (pendingOrientationResize && (rawH > rawW) == isConfigPortrait) {
                stablePreImeW = rawW
                stablePreImeH = rawH
                pendingOrientationResize = false
            }
        }
        val (fullViewW, fullViewH) = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && activity != null) {
            val bounds = activity.windowManager.currentWindowMetrics.bounds
            (bounds.width().takeIf { it > 0 } ?: rawW) to (bounds.height().takeIf { it > 0 } ?: rawH)
        } else {
            stablePreImeW to stablePreImeH
        }
        LaunchedEffect(fullViewW, fullViewH, densityDpi, config.orientation) {
            if (fullViewW > 0 && fullViewH > 0) {
                rdCtrl.updateViewportMetrics(fullViewW, fullViewH, densityDpi)
            }
        }

        val isPortrait = maxHeight > maxWidth
        val splitDeckActive = isPortrait && rdState.portraitDeckEnabled && !rdState.keyboardOpen
        val effectiveBottomInsetPx = if (!splitDeckActive && rdState.keyboardOpen) bottomKeyboardInsetPx else 0f

        LaunchedEffect(topSafeInsetPx) { rdCtrl.setTopSafeInsetPx(topSafeInsetPx) }
        LaunchedEffect(effectiveBottomInsetPx) { rdCtrl.setBottomKeyboardInsetPx(effectiveBottomInsetPx) }

        DisposableEffect(activity, view, splitDeckActive) {
            val win = activity?.window
            val controller = win?.let { WindowCompat.getInsetsController(it, view) }
            if (controller != null) {
                controller.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                if (!splitDeckActive) controller.hide(WindowInsetsCompat.Type.systemBars())
                else controller.show(WindowInsetsCompat.Type.systemBars())
            }
            onDispose { controller?.show(WindowInsetsCompat.Type.systemBars()) }
        }

        if (splitDeckActive) {
            Column(modifier = Modifier.fillMaxSize().background(Color.Black).statusBarsPadding()) {
                Box(modifier = Modifier.fillMaxWidth().weight(0.46f).zIndex(0f)) {
                    VideoViewportStage(
                        rdCtrl = rdCtrl,
                        rdState = rdState,
                        isPortrait = isPortrait,
                        topSafeInsetPx = if (activePanel != IslandPanel.NONE) topSafeInsetPx else 0f,
                        bottomSafeInsetPx = 0f
                    )
                    HostOverlayLayer(rdState, rdCtrl::retryConnect, onOpenFiles, onOpenTerminal)
                    ZoomResetPill(
                        zoom = rdState.zoom,
                        visible = rdState.zoom > 1.05f && activePanel == IslandPanel.NONE,
                        splitDeckActive = true,
                        onReset = rdCtrl::resetZoomPan,
                        modifier = Modifier.align(Alignment.BottomStart)
                    )
                }
                TouchpadDeck(
                    rdState = rdState,
                    onOpenHub = onOpenHub,
                    onOpenFiles = onOpenFiles,
                    onOpenTerminal = onOpenTerminal,
                    onToggleKeyboard = { rdCtrl.setKeyboardOpen(!rdState.keyboardOpen) },
                    onToggleFullCanvas = { rdCtrl.setPortraitDeckEnabled(false) },
                    onOpenQuality = { activePanel = IslandPanel.MORE },
                    onSendCtrlAltDel = rdCtrl::sendCtrlAltDel,
                    onSendShortcut = { k, c, a, s, w -> rdCtrl.sendKey(k, c, a, s, w) },
                    onPasteClipboard = { sendClipboardFromPhone() },
                    onMoveRelative = { dx, dy -> rdCtrl.moveCursorRelative(dx, dy) },
                    onMouseButton = rdCtrl::sendMouseButton,
                    onRightClickHoldFeedback = {
                        val (cx, cy) = rdCtrl.currentCursorNorm()
                        rdCtrl.emitClickRipple(cx, cy, true)
                    },
                    onLeftClickFeedback = {
                        val (cx, cy) = rdCtrl.currentCursorNorm()
                        rdCtrl.emitClickRipple(cx, cy, false)
                    },
                    onDragHoldChange = rdCtrl::setDragHold,
                    onWheelScroll = { dy -> rdCtrl.sendWheel(0, dy) },
                    modifier = Modifier.fillMaxWidth().weight(0.54f).zIndex(1f)
                )
            }
        } else {
            Box(modifier = Modifier.fillMaxSize().background(Color.Black)) {
                VideoViewportStage(
                    rdCtrl = rdCtrl,
                    rdState = rdState,
                    isPortrait = isPortrait,
                    topSafeInsetPx = topSafeInsetPx,
                    bottomSafeInsetPx = effectiveBottomInsetPx
                )
                HostOverlayLayer(rdState, rdCtrl::retryConnect, onOpenFiles, onOpenTerminal)
                ZoomResetPill(
                    zoom = rdState.zoom,
                    visible = rdState.zoom > 1.05f && !rdState.keyboardOpen && activePanel == IslandPanel.NONE,
                    splitDeckActive = false,
                    onReset = rdCtrl::resetZoomPan,
                    modifier = Modifier.align(Alignment.BottomStart)
                )
                AnimatedVisibility(
                    visible = rdState.keyboardOpen,
                    enter = fadeIn() + slideInVertically { it / 2 },
                    exit = fadeOut() + slideOutVertically { it / 2 },
                    modifier = Modifier.align(Alignment.BottomCenter).zIndex(2f)
                ) {
                    RdProKeyboard(
                        onSendKeyAction = { k, c, a, s, w, act -> rdCtrl.sendKey(k, c, a, s, w, act) },
                        onSendText = rdCtrl::sendText,
                        onRightClickAtCursor = {
                            val (cx, cy) = rdCtrl.currentCursorNorm()
                            rdCtrl.sendMouseButton(RdProtocol.BTN_RIGHT, RdProtocol.ACT_CLICK, cx, cy)
                            rdCtrl.emitClickRipple(cx, cy, true)
                        },
                        onPasteOrCtrlV = pasteOrCtrlV,
                        onClose = { rdCtrl.setKeyboardOpen(false) },
                        onHeightPxChanged = { h -> bottomKeyboardInsetPx = h }
                    )
                }
            }
        }

        DynamicIslandHud(
            rdState = rdState,
            activePanel = activePanel,
            windowsTab = windowsTab,
            savedLaptops = savedLaptops,
            deviceStatuses = deviceStatuses,
            activeConnection = activeConnection,
            sessions = sessions,
            loadingSessions = loadingSessions,
            creatingSession = creatingSession,
            onPanelChange = { activePanel = it },
            onWindowsTabChange = { windowsTab = it },
            onToggleKeyboard = { rdCtrl.setKeyboardOpen(!rdState.keyboardOpen) },
            onSelectScaleMode = rdCtrl::setScaleMode,
            onSelectPreset = rdCtrl::setPreset,
            onSetCursorMode = rdCtrl::setCursorMode,
            onSelectOrientation = rdCtrl::setOrientationPref,
            onSelectMonitor = rdCtrl::selectMonitor,
            onSetPortraitDeck = rdCtrl::setPortraitDeckEnabled,
            onToggleAutoSizeVirtualDisplay = rdCtrl::toggleAutoSizeVirtualDisplay,
            onToggleAudio = rdCtrl::toggleAudio,
            onToggleClipboardSync = rdCtrl::toggleClipboardSync,
            onTogglePrivacyScreen = rdCtrl::togglePrivacyScreen,
            onSendCtrlAltDel = rdCtrl::sendCtrlAltDel,
            onSendShortcut = { k, c, a, s, w -> rdCtrl.sendKey(k, c, a, s, w) },
            onPasteClipboard = { sendClipboardFromPhone() },
            onOpenGestureGuide = { activePanel = IslandPanel.NONE; manualGuideOpen = true },
            onResetZoom = { rdCtrl.resetZoomPan(); activePanel = IslandPanel.NONE },
            onToggleTheme = onToggleTheme,
            onProbeDevices = onProbeDevices,
            onSwitchDevice = onSwitchDevice,
            onRefreshTerminals = onRefreshTerminals,
            onOpenTerminalSession = onOpenTerminalSession,
            onQuickLaunchTerminal = onQuickLaunchTerminal,
            onOpenHub = onOpenHub,
            onOpenTerminal = onOpenTerminal,
            onExitRemoteScreen = onExitRemoteScreen,
            onTopSafeInsetPxChanged = { topPx -> topSafeInsetPx = topPx },
            showCapsule = !splitDeckActive || activePanel != IslandPanel.NONE,
            windowsUserLabel = windowsUserLabel,
            onSwitchWindowsUser = onSwitchWindowsUser,
            modifier = Modifier.zIndex(3f)
        )
    }

    if (showFirstTimeGuide || manualGuideOpen) {
        RdGestureGuideDialog(onDismiss = {
            if (showFirstTimeGuide) { autoGuideShown = true; onMarkGestureGuideSeen() }
            manualGuideOpen = false
        })
    }
}

private tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.findActivity()
    else -> null
}
