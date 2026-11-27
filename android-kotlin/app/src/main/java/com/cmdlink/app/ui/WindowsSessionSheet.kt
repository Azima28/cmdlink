package com.cmdlink.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.cmdlink.app.data.VerifyInfo
import com.cmdlink.app.data.WindowsUserSession

internal fun formatWindowsSessionBadge(status: VerifyInfo?): String {
    if (status == null) return ""
    val user = status.windowsUser.trim()
    val kind = when {
        status.isRdp -> "RDP"
        status.sessionState.equals("disconnected", ignoreCase = true) -> "Disconnected"
        status.sessionId > 0 -> "Monitor"
        else -> ""
    }
    return when {
        user.isNotBlank() && kind.isNotBlank() -> "$user - $kind"
        user.isNotBlank() -> user
        status.sessionId > 0 -> "Lock Screen #${status.sessionId}"
        else -> ""
    }
}

@Composable
internal fun WindowsSessionSheetContent(
    state: AppUiState,
    onRefresh: () -> Unit,
    onSelectSession: (target: String, label: String) -> Unit,
    onDismiss: () -> Unit
) {
    val wb = LocalWorkbench.current
    val hostStatus = state.activeHostStatus
    val canSwitch = hostStatus?.canSwitchSession ?: false
    val currentUser = hostStatus?.windowsUser.orEmpty().ifBlank { "Session #${hostStatus?.sessionId ?: 0}" }
    val targetMode = state.winSessionTargetMode.ifBlank { hostStatus?.targetSessionMode ?: "auto" }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .navigationBarsPadding()
            .padding(horizontal = 20.dp)
            .padding(bottom = 18.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text("Windows User & Session", color = wb.inkPrimary, fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
                Text(
                    text = "${state.hostName.ifBlank { "PC" }} - Currently in $currentUser",
                    color = wb.inkSecondary, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis
                )
            }
            IconButton(onClick = onRefresh, enabled = !state.loadingWinSessions && !state.switchingWinSession, modifier = Modifier.size(44.dp)) {
                if (state.loadingWinSessions) {
                    CircularProgressIndicator(strokeWidth = 2.dp, color = wb.accent, modifier = Modifier.size(18.dp))
                } else {
                    Icon(CmdIcons.Refresh, "Refresh Windows sessions", tint = wb.inkSecondary, modifier = Modifier.size(19.dp))
                }
            }
        }

        if (!canSwitch) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(12.dp))
                    .background(Color(0x24F59E0B))
                    .border(1.dp, Color(0x55F59E0B), RoundedCornerShape(12.dp))
                    .padding(12.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalAlignment = Alignment.Top
            ) {
                Icon(CmdIcons.Shield, null, tint = Color(0xFFF59E0B), modifier = Modifier.size(18.dp))
                Text(
                    text = "Running inside $currentUser's user process. To switch between Windows users from your phone, enable System Boot Startup on the PC (or open CmdLink directly inside the target user's RDP session).",
                    color = wb.inkPrimary, fontSize = 12.sp, lineHeight = 16.sp
                )
            }
        }

        if (!state.winSessionsError.isNullOrBlank()) {
            Text(state.winSessionsError, color = wb.danger, fontSize = 12.sp)
        }

        if (state.switchingWinSession) {
            Row(
                modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(wb.surfaceAlt).padding(14.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)
            ) {
                CircularProgressIndicator(strokeWidth = 2.5.dp, color = wb.accent, modifier = Modifier.size(20.dp))
                Text("Switching Windows session and reconnecting...", color = wb.inkPrimary, fontSize = 13.sp, fontWeight = FontWeight.Medium)
            }
        }

        Column(
            modifier = Modifier.fillMaxWidth().verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            if (state.windowsSessions.isEmpty() && !state.loadingWinSessions) {
                Box(
                    modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(wb.surfaceAlt).padding(16.dp),
                    contentAlignment = Alignment.Center
                ) {
                    Text("No active Windows sessions reported", color = wb.inkSecondary, fontSize = 12.sp)
                }
            } else {
                state.windowsSessions.forEach { sess ->
                    WindowsSessionRow(
                        session = sess,
                        canSwitch = canSwitch && !state.switchingWinSession,
                        onClick = {
                            val target = if (sess.userName.isNotBlank()) "user:${sess.userName}" else "sid:${sess.sessionId}"
                            val label = sess.userName.ifBlank { "Session ${sess.sessionId}" }
                            onSelectSession(target, label)
                        }
                    )
                }
            }
        }

        if (canSwitch && !targetMode.equals("auto", ignoreCase = true)) {
            OutlinedButton(
                onClick = { onSelectSession("auto", "Auto") },
                enabled = !state.switchingWinSession,
                shape = RoundedCornerShape(12.dp),
                modifier = Modifier.fillMaxWidth().height(46.dp)
            ) {
                Text("Reset Pin to Auto (Match Owner)", color = wb.inkPrimary, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
            }
        } else {
            Spacer(Modifier.height(2.dp))
            OutlinedButton(onClick = onDismiss, shape = RoundedCornerShape(12.dp), modifier = Modifier.fillMaxWidth().height(46.dp)) {
                Text("Close", color = wb.inkSecondary, fontSize = 13.sp, fontWeight = FontWeight.Medium)
            }
        }
    }
}

@Composable
private fun WindowsSessionRow(
    session: WindowsUserSession,
    canSwitch: Boolean,
    onClick: () -> Unit
) {
    val wb = LocalWorkbench.current
    val dotColor = when (session.state.lowercase()) {
        "active" -> wb.live
        "connected" -> Color(0xFF60A5FA)
        "disconnected" -> Color(0xFFF59E0B)
        else -> wb.inkSecondary
    }
    val typeBadge = when {
        session.isRdp -> "RDP"
        session.state.equals("disconnected", ignoreCase = true) -> "Disconnected"
        else -> "Monitor"
    }
    val title = session.userName.ifBlank { "Lock Screen" }
    val sub = buildString {
        append("Session #${session.sessionId}")
        if (session.station.isNotBlank()) append(" - ${session.station}")
        append(" - ${session.state.replaceFirstChar { it.uppercase() }}")
        if (session.homeDir.isNotBlank()) append("\n${session.homeDir}")
    }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(if (session.isCurrent) wb.accentMuted.copy(alpha = 0.45f) else wb.surfaceAlt)
            .border(1.dp, if (session.isCurrent) wb.accent else wb.borderInteractive, RoundedCornerShape(14.dp))
            .clickable(enabled = canSwitch && !session.isCurrent, onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        Box(modifier = Modifier.size(9.dp).clip(CircleShape).background(dotColor))
        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(title, color = wb.inkPrimary, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Box(
                    modifier = Modifier.clip(RoundedCornerShape(6.dp)).background(wb.surface).padding(horizontal = 6.dp, vertical = 2.dp)
                ) {
                    Text(typeBadge, color = if (session.isRdp) wb.accentText else wb.inkSecondary, fontSize = 10.sp, fontWeight = FontWeight.SemiBold)
                }
            }
            Text(sub, color = wb.inkSecondary, fontFamily = FontFamily.Monospace, fontSize = 11.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
        Spacer(Modifier.width(4.dp))
        Text(
            text = when {
                session.isCurrent -> "Active"
                canSwitch -> "Switch"
                else -> "Locked"
            },
            color = when {
                session.isCurrent -> wb.liveText
                canSwitch -> wb.accentText
                else -> wb.inkSecondary
            },
            fontSize = 12.sp,
            fontWeight = FontWeight.SemiBold
        )
    }
}
