package com.cmdlink.app.ui

import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.viewmodel.compose.viewModel
import com.cmdlink.app.data.HostUrlHelper
import com.cmdlink.app.rd.RemoteScreen

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AppRoot(
    incomingPairLink: String? = null,
    onConsumedPairLink: () -> Unit = {},
    incomingShareUris: List<Uri> = emptyList(),
    onConsumedShareUris: () -> Unit = {},
    vm: CmdLinkViewModel = viewModel(),
    onThemeChanged: (Boolean) -> Unit
) {
    val state by vm.state.collectAsState()
    val rdState by vm.rdCtrl.uiState.collectAsState()
    val transferState by vm.transferState.collectAsState()
    val clipboard = LocalClipboardManager.current
    val lifecycleOwner = LocalLifecycleOwner.current
    var pendingPairRaw by remember { mutableStateOf<String?>(null) }
    var pendingShareUris by remember { mutableStateOf<List<Uri>>(emptyList()) }
    val pendingPairInfo = remember(pendingPairRaw) {
        pendingPairRaw?.let { HostUrlHelper.parsePairingUri(it) }
    }

    DisposableEffect(lifecycleOwner, vm) {
        val observer = LifecycleEventObserver { _, event ->
            when (event) {
                Lifecycle.Event.ON_START -> vm.onAppForegrounded()
                Lifecycle.Event.ON_STOP -> vm.onAppBackgrounded()
                else -> Unit
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    LaunchedEffect(incomingPairLink) {
        if (!incomingPairLink.isNullOrBlank()) {
            val parsed = HostUrlHelper.parsePairingUri(incomingPairLink)
            if (parsed != null) pendingPairRaw = incomingPairLink
            else vm.handlePairingText(incomingPairLink)
            onConsumedPairLink()
        }
    }

    LaunchedEffect(incomingShareUris) {
        if (incomingShareUris.isNotEmpty()) {
            pendingShareUris = incomingShareUris
            onConsumedShareUris()
        }
    }

    LaunchedEffect(state.darkTheme, state.screen) {
        onThemeChanged(state.darkTheme || state.screen == AppScreen.REMOTE_SCREEN)
    }

    BackHandler(enabled = state.screen == AppScreen.REMOTE_SCREEN) { vm.exitRemoteScreen() }
    BackHandler(enabled = state.screen == AppScreen.SCREEN_PREVIEW) { vm.navigateToDeviceHub() }
    BackHandler(enabled = state.screen == AppScreen.TERMINAL && state.activeSession == null) { vm.navigateToDeviceHub() }
    BackHandler(enabled = state.screen == AppScreen.DEVICE_HUB) { vm.disconnectHost() }
    BackHandler(enabled = state.screen == AppScreen.QR_SCANNER) { vm.closeQrScanner() }

    val pasteFromClipboard: () -> Unit = { vm.handlePairingText(clipboard.getText()?.text.orEmpty()) }
    val filteredDevices = remember(state.savedLaptops, state.selectedGroupId, state.deviceSearchQuery) {
        vm.fleet.filterDevices(state.savedLaptops, state.selectedGroupId, state.deviceSearchQuery)
    }
    val activeShellCount = remember(state.sessions, state.activeSession, state.sessionAlive) {
        val active = state.activeSession
        val running = state.sessions.count { (it.kind == "pty" || it.attached) && it.alive }
        val extra = if (active != null && state.sessionAlive && state.sessions.none { it.id == active.id }) 1 else 0
        running + extra
    }

    CmdLinkTheme(darkTheme = state.darkTheme) {
        val wb = LocalWorkbench.current
        val density = LocalDensity.current
        val imeOpen = WindowInsets.ime.getBottom(density) > 0
        val showWorkspaceTabs = state.screen == AppScreen.DEVICE_HUB ||
            state.screen == AppScreen.SCREEN_PREVIEW ||
            state.screen == AppScreen.FILES ||
            state.screen == AppScreen.TERMINAL
        val bottomBarVisible = showWorkspaceTabs && !(state.screen == AppScreen.TERMINAL && imeOpen)

        Box(modifier = Modifier.fillMaxSize()) {
            Column(modifier = Modifier.fillMaxSize()) {
                Box(modifier = Modifier.weight(1f)) {
                    when (state.screen) {
                        AppScreen.FLEET -> FleetScreen(
                            state = state, filteredDevices = filteredDevices,
                            onOpenQrScanner = vm::openQrScanner, onPastePairLink = pasteFromClipboard,
                            onQuickConnect = vm::submitQuickConnect, onConnectSavedLaptop = vm::connectSavedLaptop,
                            onToggleFavorite = vm.fleet::toggleFavorite, onUpdateDeviceMeta = vm.fleet::updateDeviceMeta,
                            onRemoveSavedLaptop = vm.fleet::removeDevice, onSelectGroup = vm.fleet::selectGroupFilter,
                            onSearchChange = vm.fleet::updateDeviceSearch, onAddGroup = vm.fleet::addGroup,
                            onRenameGroup = vm.fleet::renameGroup, onDeleteGroup = vm.fleet::deleteGroup,
                            onProbeFleet = vm.fleet::probeCurrentFleet, onHostChange = vm::updateHostInput,
                            onPortChange = vm::updatePortInput, onPinChange = vm::updatePinInput,
                            onScanWifi = vm::scanWifiHosts, onSelectAddress = vm::selectDiscoveredAddress,
                            onConnectManual = { vm.connect() }, onCopyBanner = vm::showBanner, onToggleTheme = vm::toggleTheme
                        )
                        AppScreen.QR_SCANNER -> QrScannerScreen(
                            onQrScanned = vm::handlePairingText, onPasteLink = pasteFromClipboard, onBack = vm::closeQrScanner
                        )
                        AppScreen.DEVICE_HUB -> DeviceHubScreen(
                            state = state, rdState = rdState, transferState = transferState, activeShellCount = activeShellCount,
                            onBack = vm::disconnectHost, onSwitchLaptop = { laptop -> vm.connectSavedLaptopInPlace(laptop, AppScreen.DEVICE_HUB) },
                            onAddLaptop = vm::disconnectHost, onToggleTheme = vm::toggleTheme, onDisconnect = vm::disconnectHost,
                            onSelectPreset = vm.rdCtrl::setPreset, onSelectOrientation = vm.rdCtrl::setOrientationPref,
                            onOpenRemoteDesktop = { vm.enterRemoteControl(AppScreen.DEVICE_HUB) },
                            onOpenTerminal = { vm.navigateToTerminal(openWindows = false) },
                            onOpenTerminalWindows = { vm.navigateToTerminal(openWindows = true) },
                            onQuickLaunchShell = vm::quickLaunchShell, onOpenFiles = vm::navigateToFiles,
                            onOpenFolderShortcut = vm::openFilesAtShortcut, onSelectPreferredMode = vm::setPreferredLandingTab,
                            onToggleAutoEnter = vm::setAutoEnterPreferredMode, onToggleTransferTray = vm.transfers::toggleTrayExpanded,
                            onCancelTransfer = vm.transfers::cancelTransfer,
                            onRetryTransfer = { id -> vm.transfers.retryTransfer(id, state.activeConnection) },
                            onDismissTransfer = vm.transfers::dismissTask, onClearTransfers = vm.transfers::clearFinished,
                            onSwitchWindowsUser = vm.sessionFlow::openWinSessionSheet
                        )
                        AppScreen.SCREEN_PREVIEW -> ScreenPreviewScreen(
                            state = state, rdState = rdState, onBackToHub = vm::navigateToDeviceHub,
                            onRefreshPreview = { vm.refreshScreenPreview(silent = false) },
                            onEnterRemoteControl = { vm.enterRemoteControl(AppScreen.SCREEN_PREVIEW) },
                            onSelectScaleMode = vm.rdCtrl::setScaleMode, onSelectPreset = vm.rdCtrl::setPreset,
                            onSelectOrientation = vm.rdCtrl::setOrientationPref,
                            onSelectMonitor = { id -> vm.rdCtrl.selectMonitor(id); vm.refreshScreenPreview(silent = false) },
                            onToggleAudio = vm.rdCtrl::toggleAudio, onToggleClipboardSync = vm.rdCtrl::toggleClipboardSync,
                            onSwitchLaptop = { laptop -> vm.connectSavedLaptopInPlace(laptop, AppScreen.SCREEN_PREVIEW) },
                            onAddLaptop = vm::disconnectHost, onToggleTheme = vm::toggleTheme, onDisconnect = vm::disconnectHost,
                            onSetAutoSizeVirtualDisplay = vm.rdCtrl::setAutoSizeVirtualDisplay,
                            onSwitchWindowsUser = vm.sessionFlow::openWinSessionSheet
                        )
                        AppScreen.REMOTE_SCREEN -> RemoteScreen(
                            rdCtrl = vm.rdCtrl, rdState = rdState,
                            savedLaptops = state.savedLaptops, deviceStatuses = state.deviceStatuses,
                            activeConnection = state.activeConnection, sessions = state.sessions,
                            loadingSessions = state.loadingSessions, creatingSession = state.creatingSession,
                            hasSeenGestureGuide = state.hasSeenRdGestureGuide,
                            onMarkGestureGuideSeen = vm::markGestureGuideSeen,
                            onExitRemoteScreen = vm::exitRemoteScreen,
                            onOpenHub = vm::navigateToDeviceHub, onOpenFiles = vm::navigateToFiles,
                            onOpenTerminal = { vm.navigateToTerminal(openWindows = false) },
                            onProbeDevices = vm.fleet::probeCurrentFleet,
                            onSwitchDevice = { laptop -> vm.connectSavedLaptopInPlace(laptop, AppScreen.REMOTE_SCREEN) },
                            onRefreshTerminals = { vm.sessionFlow.refreshSessions(silent = false) },
                            onOpenTerminalSession = vm::openTerminalSession,
                            onQuickLaunchTerminal = vm::quickLaunchShell,
                            onToggleTheme = vm::toggleTheme,
                            windowsUserLabel = formatWindowsSessionBadge(state.activeHostStatus),
                            onSwitchWindowsUser = vm.sessionFlow::openWinSessionSheet
                        )
                        AppScreen.FILES -> FilesScreen(
                            state = state, transferState = transferState, bottomBarVisible = bottomBarVisible,
                            onRefresh = vm.files::refresh, onOpenDir = vm.files::openDir, onNavigateUp = vm.files::navigateUp,
                            onBackToHub = vm::navigateToDeviceHub, onSearchChange = vm.files::setSearchQuery,
                            onSelectSort = vm.files::setSort, onToggleHidden = vm.files::toggleShowHidden,
                            onUploadUris = vm::uploadDocuments, onDownloadEntry = vm::downloadRemoteFile,
                            onOpenOnPc = vm.files::openOnPc, onCreateFolder = vm.files::createFolder,
                            onCreateFile = vm.files::createFile, onRenameEntry = vm.files::renameEntry,
                            onCopyEntry = vm.files::copyToClipboard, onCutEntry = vm.files::cutToClipboard,
                            onPasteClipboard = vm.files::pasteClipboard, onClearClipboard = vm.files::clearClipboard,
                            onDeleteEntry = vm.files::deleteEntry, onPreviewFile = vm.files::openPreview,
                            onClosePreview = vm.files::closePreview, onOpenTerminalHere = vm::openTerminalInDir,
                            onToggleTransferTray = vm.transfers::toggleTrayExpanded, onCancelTransfer = vm.transfers::cancelTransfer,
                            onRetryTransfer = { id -> vm.transfers.retryTransfer(id, state.activeConnection) },
                            onDismissTransfer = vm.transfers::dismissTask, onClearTransfers = vm.transfers::clearFinished,
                            onCopyBanner = vm::showBanner, onSwitchLaptop = { laptop -> vm.connectSavedLaptopInPlace(laptop, AppScreen.FILES) },
                            onAddLaptop = vm::disconnectHost, onToggleTheme = vm::toggleTheme, onDisconnect = vm::disconnectHost,
                            onSwitchWindowsUser = vm.sessionFlow::openWinSessionSheet
                        )
                        AppScreen.TERMINAL -> TerminalScreen(
                            state = state, bottomBarVisible = bottomBarVisible, onBackToHub = vm::navigateToDeviceHub,
                            onExitToSessionList = vm::exitTerminalSessionToList,
                            onSessionsSheetToggle = vm.sessionFlow::setSessionsSheetOpen,
                            onRefreshSessions = { vm.sessionFlow.refreshSessions(silent = false) },
                            onToggleAutoRefresh = vm::toggleAutoRefresh, onToggleHidden = vm::setIncludeHidden,
                            onQuickLaunchShell = vm::quickLaunchShell, onCreateSession = vm.sessionFlow::createNewSession,
                            onLoadPickerRoots = vm.files::fetchPickerRoots, onListPickerDir = vm.files::fetchPickerDir,
                            onCreatePickerFolder = vm.files::createPickerDir, onCopyBanner = vm::showBanner,
                            onSwitchSession = vm.sessionFlow::openSession, onFocusSession = vm.sessionFlow::focusSessionOnLaptop,
                            onSendCtrlC = { id -> vm.sessionFlow.sendSignal("ctrl_c", id) },
                            onCloseSession = vm.sessionFlow::closeOrKillSession,
                            onSwitchLaptop = { laptop -> vm.connectSavedLaptopInPlace(laptop, AppScreen.TERMINAL) },
                            onAddLaptop = vm::disconnectHost, onDisconnect = vm::disconnectHost,
                            onSendCommandLine = vm.sessionFlow::sendCommandLine, onSendPastedText = vm.sessionFlow::sendPastedText,
                            onSendRaw = vm.terminal::sendRaw, onSendKey = vm.terminal::sendKey,
                            onResizeTerminal = vm.terminal::resize, onReconnect = vm::reconnectActiveTerminal,
                            onToggleDirectKey = vm::toggleDirectKeyMode, onAddSnippet = vm::addSnippet,
                            onRemoveSnippet = vm::removeSnippet, onAdjustFont = vm::adjustFontSize,
                            onToggleWrap = vm::toggleWordWrap, onToggleAutoScroll = vm::toggleAutoScroll,
                            onToggleTheme = vm::toggleTheme, onClearTerminal = vm.terminal::clearTerminal,
                            onCopyAll = vm.terminal::plainText, onLoadMoreHistory = { manual -> vm.terminal.requestOlderHistory(manual) },
                            onSwitchWindowsUser = vm.sessionFlow::openWinSessionSheet
                        )
                    }
                }

                if (bottomBarVisible) {
                    WorkspaceBottomNavBar(
                        screen = state.screen, transferActiveCount = transferState.activeCount, activeShellCount = activeShellCount,
                        onSelectHub = { if (state.screen != AppScreen.DEVICE_HUB) vm.navigateToDeviceHub() },
                        onSelectScreen = { if (state.screen != AppScreen.SCREEN_PREVIEW) vm.navigateToScreenPreview() },
                        onSelectFiles = { if (state.screen != AppScreen.FILES) vm.navigateToFiles() },
                        onSelectTerminal = { if (state.screen != AppScreen.TERMINAL) vm.navigateToTerminal(openWindows = false) }
                    )
                }
            }

            BannerOverlay(
                bannerMessage = state.bannerMessage,
                bannerSeq = state.bannerSeq,
                onDismiss = { seq -> vm.clearBanner(seq) },
                modifier = Modifier.align(Alignment.TopCenter).zIndex(10f)
            )

            if (pendingPairRaw != null && pendingPairInfo != null) {
                ExternalPairConfirmDialog(
                    info = pendingPairInfo,
                    onConfirm = { val raw = pendingPairRaw!!; pendingPairRaw = null; vm.handlePairingText(raw) },
                    onDismiss = { pendingPairRaw = null }
                )
            }

            if (state.winSessionSheetOpen && state.activeConnection != null) {
                ModalBottomSheet(
                    onDismissRequest = vm.sessionFlow::closeWinSessionSheet,
                    sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
                    containerColor = wb.surface, contentColor = wb.inkPrimary,
                    shape = RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp), modifier = Modifier.statusBarsPadding()
                ) {
                    SyncSheetSystemBars(statusDark = wb.isDark || state.screen == AppScreen.REMOTE_SCREEN, navDark = wb.isDark)
                    WindowsSessionSheetContent(
                        state = state,
                        onRefresh = { vm.sessionFlow.refreshWindowsSessions(silent = false) },
                        onSelectSession = { target, label ->
                            vm.sessionFlow.switchWindowsSession(
                                target = target, label = label,
                                onBeforeRestart = vm::prepareRestartForWinSession,
                                onReconnect = vm::reconnectAfterWinSessionSwitch
                            )
                        },
                        onDismiss = vm.sessionFlow::closeWinSessionSheet
                    )
                }
            }

            if (pendingShareUris.isNotEmpty()) {
                ModalBottomSheet(
                    onDismissRequest = { pendingShareUris = emptyList() },
                    sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
                    containerColor = wb.surface, contentColor = wb.inkPrimary,
                    shape = RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp), modifier = Modifier.statusBarsPadding()
                ) {
                    SyncSheetSystemBars(statusDark = wb.isDark || state.screen == AppScreen.REMOTE_SCREEN, navDark = wb.isDark)
                    ShareToPcSheetContent(
                        state = state, sharedUris = pendingShareUris, resolveFileInfo = vm.transfers::resolveLocalFile,
                        onConfirmSend = { laptop, preset -> val uris = pendingShareUris; pendingShareUris = emptyList(); vm.shareFilesToPc(laptop, preset, uris) },
                        onPairPc = { pendingShareUris = emptyList(); if (state.activeConnection != null) vm.disconnectHost(); vm.openQrScanner() },
                        onDismiss = { pendingShareUris = emptyList() }
                    )
                }
            }
        }
    }
}
