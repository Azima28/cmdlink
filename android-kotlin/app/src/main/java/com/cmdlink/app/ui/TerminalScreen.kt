package com.cmdlink.app.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.cmdlink.app.data.FsListing
import com.cmdlink.app.data.FsRoots
import com.cmdlink.app.data.LaunchMode
import com.cmdlink.app.data.SavedLaptop
import com.cmdlink.app.data.SessionInfo
import com.cmdlink.app.data.ShellPreset

@Composable
fun TerminalScreen(
    state: AppUiState,
    bottomBarVisible: Boolean,
    onBackToHub: () -> Unit,
    onExitToSessionList: () -> Unit,
    onSessionsSheetToggle: (Boolean) -> Unit,
    onRefreshSessions: () -> Unit,
    onToggleAutoRefresh: () -> Unit,
    onToggleHidden: (Boolean) -> Unit,
    onQuickLaunchShell: (ShellPreset) -> Unit,
    onCreateSession: (ShellPreset, LaunchMode, String) -> Unit,
    onLoadPickerRoots: suspend () -> Result<FsRoots>,
    onListPickerDir: suspend (String) -> Result<FsListing>,
    onCreatePickerFolder: suspend (String, String) -> Result<Unit>,
    onCopyBanner: (String) -> Unit,
    onSwitchSession: (SessionInfo) -> Unit,
    onFocusSession: (String) -> Unit,
    onSendCtrlC: (String) -> Unit,
    onCloseSession: (SessionInfo, Boolean) -> Unit,
    onSwitchLaptop: (SavedLaptop) -> Unit,
    onAddLaptop: () -> Unit,
    onDisconnect: () -> Unit,
    onSendCommandLine: (String) -> Unit,
    onSendPastedText: (rawText: String, submitWithEnter: Boolean) -> Unit,
    onSendRaw: (String) -> Unit,
    onSendKey: (key: String, ctrl: Boolean, alt: Boolean, shift: Boolean, win: Boolean) -> Unit,
    onResizeTerminal: (cols: Int, rows: Int) -> Unit,
    onReconnect: () -> Unit,
    onToggleDirectKey: () -> Unit,
    onAddSnippet: (String) -> Unit,
    onRemoveSnippet: (String) -> Unit,
    onAdjustFont: (Float) -> Unit,
    onToggleWrap: () -> Unit,
    onToggleAutoScroll: () -> Unit,
    onToggleTheme: () -> Unit,
    onClearTerminal: () -> Unit,
    onCopyAll: () -> String,
    onLoadMoreHistory: (Boolean) -> Unit,
    onSwitchWindowsUser: (() -> Unit)? = null
) {
    val wb = LocalWorkbench.current
    val clipboard = LocalClipboardManager.current
    val active = state.activeSession
    val listState = key(active?.id) { rememberLazyListState() }

    var mods by remember { mutableStateOf(ModifierState()) }
    var showOverflowMenu by remember { mutableStateOf(false) }
    var showSwitcherMenu by remember { mutableStateOf(false) }
    var showWindowsSheet by remember { mutableStateOf(false) }
    var showNewShellSheet by remember { mutableStateOf(false) }
    var showSnippets by remember { mutableStateOf(false) }
    var confirmKill by remember { mutableStateOf(false) }

    BackHandler(enabled = active != null) { onExitToSessionList() }

    LaunchedEffect(active?.id) {
        if (active == null) {
            showWindowsSheet = false
            showOverflowMenu = false
            showSwitcherMenu = false
        }
    }

    LaunchedEffect(state.openWindowsSheetToken) {
        if (state.openWindowsSheetToken > 0 && state.activeSession != null) {
            showWindowsSheet = true
        }
    }

    DisposableEffect(showWindowsSheet) {
        onSessionsSheetToggle(showWindowsSheet)
        onDispose { if (showWindowsSheet) onSessionsSheetToggle(false) }
    }

    val rootInsetsMod = if (bottomBarVisible) {
        Modifier.windowInsetsPadding(WindowInsets.navigationBars.only(WindowInsetsSides.Horizontal))
    } else {
        Modifier.windowInsetsPadding(WindowInsets.ime.union(WindowInsets.navigationBars))
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(if (active == null) wb.canvas else wb.terminalBg)
            .statusBarsPadding()
            .then(rootInsetsMod)
    ) {
        if (active == null) {
            WorkspaceTopBar(
                state = state,
                onBack = onBackToHub,
                onSwitchLaptop = onSwitchLaptop,
                onAddLaptop = onAddLaptop,
                onToggleTheme = onToggleTheme,
                onDisconnect = onDisconnect,
                onRefresh = onRefreshSessions,
                onSwitchWindowsUser = onSwitchWindowsUser
            )

            Row(
                modifier = Modifier.fillMaxWidth().background(wb.surface).padding(horizontal = 16.dp, vertical = 10.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                Button(
                    onClick = { onQuickLaunchShell(ShellPreset.POWERSHELL) },
                    enabled = !state.creatingSession,
                    shape = RoundedCornerShape(12.dp),
                    colors = ButtonDefaults.buttonColors(containerColor = wb.accent, contentColor = wb.onAccent),
                    contentPadding = PaddingValues(horizontal = 12.dp),
                    modifier = Modifier.weight(1.2f).height(46.dp)
                ) { Text("PowerShell", fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1) }

                OutlinedButton(
                    onClick = { onQuickLaunchShell(ShellPreset.CMD) },
                    enabled = !state.creatingSession,
                    shape = RoundedCornerShape(12.dp),
                    border = BorderStroke(1.dp, wb.borderInteractive),
                    contentPadding = PaddingValues(horizontal = 12.dp),
                    modifier = Modifier.weight(1f).height(46.dp)
                ) { Text("CMD", color = wb.inkPrimary, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1) }

                Box(
                    modifier = Modifier
                        .size(46.dp)
                        .clip(RoundedCornerShape(12.dp))
                        .background(wb.accentMuted)
                        .clickable(enabled = !state.creatingSession) { showNewShellSheet = true },
                    contentAlignment = Alignment.Center
                ) { Icon(CmdIcons.Plus, "Custom shell and folder", tint = wb.accentText, modifier = Modifier.size(19.dp)) }
            }
            HorizontalDivider(thickness = 0.5.dp, color = wb.border.copy(alpha = 0.7f))

            SessionsListBody(
                state = state,
                onRefresh = onRefreshSessions,
                onToggleAutoRefresh = onToggleAutoRefresh,
                onToggleHidden = onToggleHidden,
                onOpenSession = onSwitchSession,
                onOpenNewShell = { showNewShellSheet = true },
                onFocusSession = onFocusSession,
                onSendCtrlC = onSendCtrlC,
                onCloseOrKill = onCloseSession,
                modifier = Modifier.fillMaxWidth().weight(1f)
            )
        } else {
            // Unified 56dp header bar (dropdown + Windows pill, no duplicate session chip row!)
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(56.dp)
                    .background(wb.surface)
                    .padding(start = 4.dp, end = 4.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                IconButton(onClick = onExitToSessionList, modifier = Modifier.size(44.dp)) {
                    Icon(CmdIcons.Back, "Back to terminal sessions", tint = wb.inkPrimary, modifier = Modifier.size(20.dp))
                }

                Box(modifier = Modifier.weight(1f)) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(10.dp))
                            .clickable { showSwitcherMenu = true }
                            .padding(horizontal = 6.dp, vertical = 4.dp)
                    ) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Box(
                                modifier = Modifier.size(8.dp).clip(CircleShape).background(
                                    when { !state.sessionAlive -> wb.danger; state.wsConnected -> wb.live; else -> wb.accent }
                                )
                            )
                            Spacer(Modifier.width(7.dp))
                            Text(
                                text = state.terminalTitle.ifBlank { "Terminal" },
                                color = wb.inkPrimary,
                                fontSize = 14.sp,
                                fontWeight = FontWeight.SemiBold,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f, fill = false)
                            )
                            Spacer(Modifier.width(4.dp))
                            Icon(CmdIcons.ChevronDown, "Switch session", tint = wb.inkSecondary, modifier = Modifier.size(14.dp))
                        }
                        Text(
                            text = "${active.shell} - PID ${active.pid} - ${state.wsStatus}",
                            color = wb.inkSecondary,
                            fontFamily = FontFamily.Monospace,
                            fontSize = 11.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis
                        )
                    }

                    DropdownMenu(expanded = showSwitcherMenu, onDismissRequest = { showSwitcherMenu = false }, containerColor = wb.surface) {
                        state.sessions.forEach { sess ->
                            val isCurrent = sess.id == active.id
                            DropdownMenuItem(
                                text = {
                                    Column {
                                        Text(
                                            text = sess.title.ifBlank { "${sess.shell} (${sess.pid})" },
                                            color = if (isCurrent) wb.accentText else wb.inkPrimary,
                                            fontWeight = if (isCurrent) FontWeight.SemiBold else FontWeight.Normal,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis
                                        )
                                        Text("${sess.hostBadge} - PID ${sess.pid}", color = wb.inkSecondary, fontFamily = FontFamily.Monospace, fontSize = 11.sp)
                                    }
                                },
                                onClick = { showSwitcherMenu = false; if (!isCurrent) onSwitchSession(sess) }
                            )
                        }
                        if (state.sessions.isNotEmpty()) HorizontalDivider(color = wb.border)
                        DropdownMenuItem(
                            text = { Text("Browse PC Windows...", color = wb.accentText, fontWeight = FontWeight.SemiBold) },
                            onClick = { showSwitcherMenu = false; showWindowsSheet = true }
                        )
                    }
                }

                Box(
                    modifier = Modifier
                        .height(36.dp)
                        .clip(RoundedCornerShape(18.dp))
                        .background(wb.surfaceAlt)
                        .clickable { showWindowsSheet = true }
                        .padding(horizontal = 12.dp),
                    contentAlignment = Alignment.Center
                ) {
                    val countSuffix = if (state.sessions.isNotEmpty()) " (${state.sessions.size})" else ""
                    Text("Windows$countSuffix", color = wb.inkPrimary, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
                }

                IconButton(onClick = { showNewShellSheet = true }, modifier = Modifier.size(44.dp)) {
                    Icon(CmdIcons.Plus, "New shell", tint = wb.accentText, modifier = Modifier.size(19.dp))
                }

                Box {
                    IconButton(onClick = { showOverflowMenu = true }, modifier = Modifier.size(44.dp)) {
                        Icon(CmdIcons.More, "Terminal options", tint = wb.inkPrimary)
                    }
                    TerminalOverflowMenu(
                        expanded = showOverflowMenu, onDismiss = { showOverflowMenu = false },
                        state = state, active = active,
                        onOpenSnippets = { showSnippets = true },
                        onFocusOnPc = { onFocusSession(active.id) },
                        onToggleAutoScroll = onToggleAutoScroll, onAdjustFont = onAdjustFont, onToggleWrap = onToggleWrap,
                        onCopyAll = { clipboard.setText(AnnotatedString(onCopyAll())) }, onClearTerminal = onClearTerminal,
                        onToggleTheme = onToggleTheme, onReconnect = onReconnect,
                        onDetach = { onCloseSession(active, false) }, onRequestKill = { confirmKill = true },
                        onDisconnect = onDisconnect
                    )
                }
            }
            HorizontalDivider(thickness = 0.5.dp, color = wb.border.copy(alpha = 0.7f))

            if (!state.wsConnected && state.sessionAlive) {
                Row(
                    modifier = Modifier.fillMaxWidth().background(wb.surfaceAlt).padding(horizontal = 12.dp, vertical = 4.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween
                ) {
                    Text(state.wsStatus, color = wb.inkSecondary, fontSize = 12.sp, modifier = Modifier.weight(1f))
                    TextButton(onClick = onReconnect, modifier = Modifier.height(40.dp)) { Text("Reconnect", color = wb.accentText, fontWeight = FontWeight.SemiBold) }
                }
            }

            TerminalConsoleView(
                state = state,
                sessionId = active.id,
                listState = listState,
                onResizeTerminal = onResizeTerminal,
                onLoadMoreHistory = onLoadMoreHistory,
                modifier = Modifier.fillMaxWidth().weight(1f)
            )

            HorizontalDivider(thickness = 0.5.dp, color = wb.border.copy(alpha = 0.7f))
            TerminalInputDock(
                directKeyMode = state.directKeyMode, mods = mods, onModsChange = { mods = it },
                onToggleDirectKey = onToggleDirectKey, onSendCommandLine = onSendCommandLine,
                onSendPastedText = onSendPastedText, onSendRaw = onSendRaw, onSendKey = onSendKey
            )
            PcKeyboardBar(
                mods = mods, onModsChange = { mods = it }, onKey = onSendKey,
                onPasteOrCtrlV = {
                    val clip = clipboard.getText()?.text
                    if (!clip.isNullOrEmpty()) onSendPastedText(clip, false) else onSendKey("v", true, false, false, false)
                }
            )
        }
    }

    TerminalModals(
        state = state, active = active, showWindowsSheet = showWindowsSheet,
        showNewShellSheet = showNewShellSheet, showSnippets = showSnippets, confirmKill = confirmKill,
        onDismissWindows = { showWindowsSheet = false }, onDismissNewShell = { showNewShellSheet = false },
        onDismissSnippets = { showSnippets = false }, onDismissKill = { confirmKill = false },
        onRefreshSessions = onRefreshSessions, onToggleAutoRefresh = onToggleAutoRefresh,
        onToggleHidden = onToggleHidden, onSwitchSession = onSwitchSession,
        onOpenNewShellFromWindows = { showWindowsSheet = false; showNewShellSheet = true },
        onFocusSession = onFocusSession, onSendCtrlC = onSendCtrlC, onCloseSession = onCloseSession,
        onLoadPickerRoots = onLoadPickerRoots, onListPickerDir = onListPickerDir,
        onCreatePickerFolder = onCreatePickerFolder, onCopyBanner = onCopyBanner,
        onCreateSession = onCreateSession, onSendCommandLine = onSendCommandLine,
        onAddSnippet = onAddSnippet, onRemoveSnippet = onRemoveSnippet
    )
}
