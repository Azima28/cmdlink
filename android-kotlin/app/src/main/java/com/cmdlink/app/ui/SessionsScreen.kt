package com.cmdlink.app.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.cmdlink.app.data.SessionInfo

@Composable
internal fun PcWindowsSheetContent(
    state: AppUiState,
    onRefresh: () -> Unit,
    onToggleAutoRefresh: () -> Unit,
    onToggleHidden: (Boolean) -> Unit,
    onOpenSession: (SessionInfo) -> Unit,
    onOpenNewShell: () -> Unit,
    onFocusSession: (String) -> Unit,
    onSendCtrlC: (String) -> Unit,
    onCloseOrKill: (SessionInfo, Boolean) -> Unit
) {
    val wb = LocalWorkbench.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 260.dp, max = 560.dp)
            .navigationBarsPadding()
    ) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text("PC Windows & Shells", color = wb.inkPrimary, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
                Text("Attach to running consoles on ${state.hostName.ifBlank { "your PC" }}", color = wb.inkSecondary, fontSize = 12.sp)
            }
            Button(
                onClick = onOpenNewShell,
                enabled = !state.creatingSession,
                shape = RoundedCornerShape(6.dp),
                contentPadding = PaddingValues(horizontal = 12.dp),
                colors = ButtonDefaults.buttonColors(containerColor = wb.accent, contentColor = wb.onAccent),
                modifier = Modifier.height(44.dp)
            ) {
                Icon(CmdIcons.Plus, null, modifier = Modifier.size(16.dp))
                Spacer(Modifier.width(5.dp))
                Text("New Shell", fontWeight = FontWeight.SemiBold, fontSize = 12.sp)
            }
        }

        SessionsListBody(
            state = state,
            onRefresh = onRefresh,
            onToggleAutoRefresh = onToggleAutoRefresh,
            onToggleHidden = onToggleHidden,
            onOpenSession = onOpenSession,
            onOpenNewShell = onOpenNewShell,
            onFocusSession = onFocusSession,
            onSendCtrlC = onSendCtrlC,
            onCloseOrKill = onCloseOrKill,
            modifier = Modifier.fillMaxWidth().weight(1f)
        )
    }
}

@Composable
internal fun SessionsListBody(
    state: AppUiState,
    onRefresh: () -> Unit,
    onToggleAutoRefresh: () -> Unit,
    onToggleHidden: (Boolean) -> Unit,
    onOpenSession: (SessionInfo) -> Unit,
    onOpenNewShell: () -> Unit,
    onFocusSession: (String) -> Unit,
    onSendCtrlC: (String) -> Unit,
    onCloseOrKill: (SessionInfo, Boolean) -> Unit,
    modifier: Modifier = Modifier
) {
    val wb = LocalWorkbench.current
    var confirmKillTarget by remember { mutableStateOf<SessionInfo?>(null) }

    val managed = remember(state.sessions) { state.sessions.filter { it.kind == "pty" } }
    val attached = remember(state.sessions) { state.sessions.filter { it.kind == "attached" } }
    val openExternal = remember(state.sessions) { state.sessions.filter { it.kind == "external" } }

    Column(modifier = modifier) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp)
        ) {
            FilterTab("Visible", !state.includeHidden) { onToggleHidden(false) }
            FilterTab("All", state.includeHidden) { onToggleHidden(true) }
            FilterTab(if (state.autoRefreshEnabled) "Auto ON" else "Auto OFF", state.autoRefreshEnabled, onToggleAutoRefresh)
            Spacer(Modifier.weight(1f))
            OutlinedButton(
                onClick = onRefresh,
                shape = RoundedCornerShape(6.dp),
                border = BorderStroke(1.dp, wb.borderInteractive),
                contentPadding = PaddingValues(horizontal = 10.dp),
                modifier = Modifier.height(44.dp)
            ) {
                Icon(CmdIcons.Refresh, "Refresh sessions", tint = wb.inkPrimary, modifier = Modifier.size(16.dp))
            }
        }

        when {
            state.loadingSessions && state.sessions.isEmpty() -> {
                Box(modifier = Modifier.fillMaxWidth().weight(1f), contentAlignment = Alignment.Center) {
                    Column(horizontalAlignment = Alignment.CenterHorizontally) {
                        CircularProgressIndicator(color = wb.accent, strokeWidth = 2.5.dp, modifier = Modifier.size(28.dp))
                        Spacer(Modifier.height(10.dp))
                        Text("Scanning open CMD and PowerShell windows...", color = wb.inkSecondary, fontSize = 13.sp)
                    }
                }
            }
            state.sessionsError != null && state.sessions.isEmpty() -> {
                Box(modifier = Modifier.fillMaxWidth().weight(1f).padding(24.dp), contentAlignment = Alignment.Center) {
                    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        Text("Could not load PC windows", color = wb.inkPrimary, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
                        Text(state.sessionsError, color = wb.danger, fontSize = 13.sp)
                        OutlinedButton(onClick = onRefresh, shape = RoundedCornerShape(6.dp), border = BorderStroke(1.dp, wb.borderInteractive), modifier = Modifier.height(44.dp)) {
                            Text("Retry", color = wb.inkPrimary)
                        }
                    }
                }
            }
            state.sessions.isEmpty() -> {
                Box(modifier = Modifier.fillMaxWidth().weight(1f).padding(24.dp), contentAlignment = Alignment.Center) {
                    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text("No open PC console windows", color = wb.inkPrimary, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
                        Text("Use Open PowerShell or Open CMD above, or switch to All to view hidden consoles.", color = wb.inkSecondary, fontSize = 12.sp)
                        Spacer(Modifier.height(4.dp))
                        OutlinedButton(onClick = onOpenNewShell, shape = RoundedCornerShape(12.dp), border = BorderStroke(1.dp, wb.borderInteractive), modifier = Modifier.height(44.dp)) {
                            Text("Custom Shell & Folder", color = wb.accentText, fontWeight = FontWeight.SemiBold)
                        }
                    }
                }
            }
            else -> {
                LazyColumn(
                    modifier = Modifier.fillMaxWidth().weight(1f),
                    contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 20.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp)
                ) {
                    if (state.sessionsError != null) {
                        item(key = "err_banner") {
                            Box(
                                modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(6.dp)).background(wb.danger.copy(alpha = 0.14f))
                                    .border(1.dp, wb.danger.copy(alpha = 0.45f), RoundedCornerShape(6.dp)).padding(10.dp)
                            ) { Text(state.sessionsError, color = wb.danger, fontSize = 12.sp) }
                        }
                    }
                    if (managed.isNotEmpty()) {
                        item(key = "hdr_pty") { SectionLabel("Background Shells (${managed.size})") }
                        items(managed, key = { it.id }) { sess ->
                            SessionCard(sess, state.activeSession?.id == sess.id, { onOpenSession(sess) }, { onFocusSession(sess.id) }, { onSendCtrlC(sess.id) }, null) { confirmKillTarget = sess }
                        }
                    }
                    if (attached.isNotEmpty()) {
                        item(key = "hdr_attached") { SectionLabel("Attached Windows (${attached.size})") }
                        items(attached, key = { it.id }) { sess ->
                            SessionCard(sess, state.activeSession?.id == sess.id, { onOpenSession(sess) }, { onFocusSession(sess.id) }, { onSendCtrlC(sess.id) }, { onCloseOrKill(sess, false) }) { confirmKillTarget = sess }
                        }
                    }
                    if (openExternal.isNotEmpty()) {
                        item(key = "hdr_external") { SectionLabel("Open on PC (${openExternal.size})") }
                        items(openExternal, key = { it.id }) { sess ->
                            SessionCard(sess, state.activeSession?.id == sess.id, { onOpenSession(sess) }, { onFocusSession(sess.id) }, { onSendCtrlC(sess.id) }, null) { confirmKillTarget = sess }
                        }
                    }
                }
            }
        }
    }

    confirmKillTarget?.let { target ->
        AlertDialog(
            onDismissRequest = { confirmKillTarget = null },
            containerColor = wb.surface,
            titleContentColor = wb.inkPrimary,
            textContentColor = wb.inkSecondary,
            title = { Text("Terminate Process?") },
            text = { Text("Close \"${target.title}\" (PID ${target.pid}) on the laptop? Running commands inside this console will be stopped.", fontSize = 14.sp) },
            confirmButton = {
                Button(
                    onClick = { confirmKillTarget = null; onCloseOrKill(target, true) },
                    colors = ButtonDefaults.buttonColors(containerColor = if (wb.isDark) Color(0xFFDC2626) else wb.danger, contentColor = Color.White),
                    shape = RoundedCornerShape(6.dp)
                ) { Text("Terminate") }
            },
            dismissButton = { TextButton(onClick = { confirmKillTarget = null }) { Text("Cancel", color = wb.inkSecondary) } }
        )
    }
}
