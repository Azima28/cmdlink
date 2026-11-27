package com.cmdlink.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CheckboxDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.cmdlink.app.data.FsListing
import com.cmdlink.app.data.FsRoots
import com.cmdlink.app.data.LaunchMode
import com.cmdlink.app.data.SessionInfo
import com.cmdlink.app.data.ShellPreset

@Composable
internal fun TerminalHistoryBanner(
    loading: Boolean,
    hasMore: Boolean,
    autoLoadPaused: Boolean,
    isWindowsTerminal: Boolean,
    lineCount: Int,
    wordWrap: Boolean,
    onLoadMore: (Boolean) -> Unit
) {
    val wb = LocalWorkbench.current
    val mod = if (!loading && hasMore) {
        Modifier.fillMaxWidth().heightIn(min = 38.dp).clip(RoundedCornerShape(8.dp))
            .background(wb.surfaceAlt).clickable { onLoadMore(true) }
            .padding(horizontal = 12.dp, vertical = 8.dp)
    } else {
        Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp)
    }
    Row(
        modifier = mod,
        horizontalArrangement = if (wordWrap) Arrangement.Center else Arrangement.Start,
        verticalAlignment = Alignment.CenterVertically
    ) {
        when {
            loading -> {
                CircularProgressIndicator(strokeWidth = 2.dp, color = wb.accent, modifier = Modifier.size(14.dp))
                Spacer(Modifier.width(8.dp))
                Text("Loading earlier output...", color = wb.inkSecondary, fontFamily = FontFamily.Monospace, fontSize = 11.sp)
            }
            hasMore && autoLoadPaused -> {
                Text("Tap to load earlier output", color = wb.accentText, fontFamily = FontFamily.Monospace, fontSize = 11.sp)
            }
            hasMore -> {
                Text("Scroll up to load earlier output", color = wb.inkSecondary, fontFamily = FontFamily.Monospace, fontSize = 11.sp)
            }
            isWindowsTerminal && lineCount > 30 -> {
                Text("Windows Terminal viewport buffer (live output captured)", color = wb.inkSecondary, fontFamily = FontFamily.Monospace, fontSize = 11.sp)
            }
            lineCount > 45 -> {
                Text("Start of terminal history", color = wb.inkSecondary, fontFamily = FontFamily.Monospace, fontSize = 11.sp)
            }
        }
    }
}

@Composable
internal fun TerminalOverflowMenu(
    expanded: Boolean,
    onDismiss: () -> Unit,
    state: AppUiState,
    active: SessionInfo?,
    onOpenSnippets: () -> Unit,
    onFocusOnPc: () -> Unit,
    onToggleAutoScroll: () -> Unit,
    onAdjustFont: (Float) -> Unit,
    onToggleWrap: () -> Unit,
    onCopyAll: () -> Unit,
    onClearTerminal: () -> Unit,
    onToggleTheme: () -> Unit,
    onReconnect: () -> Unit,
    onDetach: () -> Unit,
    onRequestKill: () -> Unit,
    onDisconnect: () -> Unit
) {
    val wb = LocalWorkbench.current
    DropdownMenu(
        expanded = expanded,
        onDismissRequest = onDismiss,
        modifier = Modifier.background(wb.surface)
    ) {
        DropdownMenuItem(
            text = { Text("Auto Scroll", color = wb.inkPrimary) },
            trailingIcon = {
                Checkbox(
                    checked = state.autoScroll,
                    onCheckedChange = null,
                    colors = CheckboxDefaults.colors(
                        checkedColor = wb.accent,
                        checkmarkColor = wb.onAccent,
                        uncheckedColor = wb.inkSecondary
                    ),
                    modifier = Modifier.size(20.dp)
                )
            },
            onClick = { onToggleAutoScroll() }
        )
        HorizontalDivider(color = wb.border)
        DropdownMenuItem(
            text = { Text("Quick Commands", color = wb.inkPrimary) },
            onClick = { onDismiss(); onOpenSnippets() }
        )
        if (active?.isExternal == true) {
            DropdownMenuItem(
                text = { Text("Focus Window on PC", color = wb.inkPrimary) },
                onClick = { onDismiss(); onFocusOnPc() }
            )
        }
        DropdownMenuItem(
            text = { Text("Font Larger (+1sp)", color = wb.inkPrimary) },
            onClick = { onAdjustFont(1.0f); onDismiss() }
        )
        DropdownMenuItem(
            text = { Text("Font Smaller (-1sp)", color = wb.inkPrimary) },
            onClick = { onAdjustFont(-1.0f); onDismiss() }
        )
        DropdownMenuItem(
            text = { Text(if (state.wordWrap) "Word Wrap: ON" else "Word Wrap: OFF", color = wb.inkPrimary) },
            onClick = { onToggleWrap(); onDismiss() }
        )
        DropdownMenuItem(
            text = { Text("Copy Output", color = wb.inkPrimary) },
            onClick = { onCopyAll(); onDismiss() }
        )
        DropdownMenuItem(
            text = { Text("Clear Terminal", color = wb.inkPrimary) },
            onClick = { onClearTerminal(); onDismiss() }
        )
        DropdownMenuItem(
            text = { Text(if (wb.isDark) "Switch to Daylight Theme" else "Switch to Dark Theme", color = wb.inkPrimary) },
            onClick = { onToggleTheme(); onDismiss() }
        )
        if (!state.wsConnected) {
            DropdownMenuItem(
                text = { Text("Reconnect Stream", color = wb.accentText) },
                onClick = { onReconnect(); onDismiss() }
            )
        }
        if (active?.isExternal == true) {
            DropdownMenuItem(
                text = { Text("Detach (Keep Open on PC)", color = wb.inkPrimary) },
                onClick = { onDismiss(); onDetach() }
            )
        }
        if (active != null && !active.isSelf) {
            DropdownMenuItem(
                text = { Text("Terminate Process", color = wb.danger) },
                onClick = { onDismiss(); onRequestKill() }
            )
        }
        HorizontalDivider(color = wb.border)
        DropdownMenuItem(
            text = { Text("Disconnect PC", color = wb.inkSecondary) },
            onClick = { onDismiss(); onDisconnect() }
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun TerminalModals(
    state: AppUiState,
    active: SessionInfo?,
    showWindowsSheet: Boolean,
    showNewShellSheet: Boolean,
    showSnippets: Boolean,
    confirmKill: Boolean,
    onDismissWindows: () -> Unit,
    onDismissNewShell: () -> Unit,
    onDismissSnippets: () -> Unit,
    onDismissKill: () -> Unit,
    onRefreshSessions: () -> Unit,
    onToggleAutoRefresh: () -> Unit,
    onToggleHidden: (Boolean) -> Unit,
    onSwitchSession: (SessionInfo) -> Unit,
    onOpenNewShellFromWindows: () -> Unit,
    onFocusSession: (String) -> Unit,
    onSendCtrlC: (String) -> Unit,
    onCloseSession: (SessionInfo, Boolean) -> Unit,
    onLoadPickerRoots: suspend () -> Result<FsRoots>,
    onListPickerDir: suspend (String) -> Result<FsListing>,
    onCreatePickerFolder: suspend (String, String) -> Result<Unit>,
    onCopyBanner: (String) -> Unit,
    onCreateSession: (ShellPreset, LaunchMode, String) -> Unit,
    onSendCommandLine: (String) -> Unit,
    onAddSnippet: (String) -> Unit,
    onRemoveSnippet: (String) -> Unit
) {
    val wb = LocalWorkbench.current
    if (showWindowsSheet) {
        ModalBottomSheet(
            onDismissRequest = onDismissWindows,
            sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
            containerColor = wb.surface, contentColor = wb.inkPrimary, shape = RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp),
            modifier = Modifier.statusBarsPadding()
        ) {
            SyncSheetSystemBars(statusDark = wb.isDark, navDark = wb.isDark)
            PcWindowsSheetContent(
                state = state, onRefresh = onRefreshSessions, onToggleAutoRefresh = onToggleAutoRefresh, onToggleHidden = onToggleHidden,
                onOpenSession = { sess -> onDismissWindows(); onSwitchSession(sess) },
                onOpenNewShell = onOpenNewShellFromWindows,
                onFocusSession = onFocusSession, onSendCtrlC = onSendCtrlC, onCloseOrKill = onCloseSession
            )
        }
    }
    if (showNewShellSheet) {
        ModalBottomSheet(
            onDismissRequest = onDismissNewShell,
            sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
            containerColor = wb.surface, contentColor = wb.inkPrimary, shape = RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp),
            modifier = Modifier.statusBarsPadding()
        ) {
            SyncSheetSystemBars(statusDark = wb.isDark, navDark = wb.isDark)
            NewShellSheetContent(
                creating = state.creatingSession, onLoadRoots = onLoadPickerRoots, onListDir = onListPickerDir,
                onCreateFolder = onCreatePickerFolder, onCopyBanner = onCopyBanner,
                onLaunch = { shell, mode, cwd -> onDismissNewShell(); onCreateSession(shell, mode, cwd) },
                onCancel = onDismissNewShell
            )
        }
    }
    if (showSnippets) {
        ModalBottomSheet(
            onDismissRequest = onDismissSnippets,
            sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
            containerColor = wb.surface, contentColor = wb.inkPrimary, shape = RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp),
            modifier = Modifier.statusBarsPadding()
        ) {
            SyncSheetSystemBars(statusDark = wb.isDark, navDark = wb.isDark)
            SnippetsSheetContent(state.snippets, { cmd -> onDismissSnippets(); onSendCommandLine(cmd) }, onAddSnippet, onRemoveSnippet)
        }
    }
    if (confirmKill && active != null) {
        AlertDialog(
            onDismissRequest = onDismissKill, containerColor = wb.surface, titleContentColor = wb.inkPrimary, textContentColor = wb.inkSecondary,
            title = { Text("Terminate Process?") }, text = { Text("Stop \"${active.title}\" (PID ${active.pid}) on your laptop?") },
            confirmButton = {
                Button(
                    onClick = { onDismissKill(); onCloseSession(active, true) },
                    colors = ButtonDefaults.buttonColors(containerColor = if (wb.isDark) Color(0xFFDC2626) else wb.danger, contentColor = Color.White),
                    shape = RoundedCornerShape(10.dp)
                ) { Text("Terminate") }
            },
            dismissButton = { TextButton(onClick = onDismissKill) { Text("Cancel", color = wb.inkSecondary) } }
        )
    }
}
