package com.cmdlink.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.cmdlink.app.data.SavedLaptop

@Composable
internal fun WorkspaceTopBar(
    state: AppUiState,
    onBack: () -> Unit,
    onSwitchLaptop: (SavedLaptop) -> Unit,
    onAddLaptop: () -> Unit,
    onToggleTheme: () -> Unit,
    onDisconnect: () -> Unit,
    onRefresh: (() -> Unit)? = null,
    showDisconnectIcon: Boolean = false,
    onSwitchWindowsUser: (() -> Unit)? = null,
    extraActions: (@Composable RowScope.() -> Unit)? = null
) {
    val wb = LocalWorkbench.current
    var showLaptopMenu by remember { mutableStateOf(false) }

    val conn = state.activeConnection
    val pathInfo = state.activePathInfo
    val (routeBadge, routeColor) = when (conn?.activeRoute) {
        "iroh" -> when {
            pathInfo?.isLan == true -> "Direct LAN" to wb.liveText
            pathInfo?.isDirect == true -> "Direct P2P" to wb.liveText
            pathInfo?.isRelay == true -> "Relay" to wb.accentText
            else -> "Iroh P2P" to wb.liveText
        }
        "tailscale" -> "Tailscale" to wb.info
        else -> "Wi-Fi" to wb.liveText
    }
    val rttBadge = if (state.activeRttMs > 0L) "${state.activeRttMs} ms" else null
    val userBadge = remember(state.activeHostStatus) { formatWindowsSessionBadge(state.activeHostStatus) }
    val subtitleMeta = remember(conn?.activeRoute, state.activeHostStatus?.tailscaleStatus, rttBadge, conn?.host) {
        val ts = state.activeHostStatus?.tailscaleStatus.orEmpty()
        val tsText = if ((conn?.activeRoute == "iroh" || conn?.activeRoute == "lan") && ts == "running") "TS Ready" else null
        listOfNotNull(rttBadge, tsText).joinToString(" - ").ifBlank {
            if (conn != null && conn.host != "127.0.0.1") conn.host else null
        }
    }

    val groupedLaptops = remember(state.savedLaptops, state.deviceGroups) {
        val groupMap = state.deviceGroups.associateBy { it.id }
        state.savedLaptops.groupBy { groupMap[it.groupId]?.name ?: "General" }
    }

    Column(modifier = Modifier.fillMaxWidth().background(wb.surface)) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(56.dp)
                .padding(start = 4.dp, end = 6.dp),
            verticalAlignment = Alignment.CenterVertically
        ) {
            IconButton(onClick = onBack, modifier = Modifier.size(44.dp)) {
                Icon(CmdIcons.Back, "Back", tint = wb.inkPrimary, modifier = Modifier.size(20.dp))
            }

            Box(modifier = Modifier.weight(1f)) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier
                        .clip(RoundedCornerShape(10.dp))
                        .clickable { showLaptopMenu = true }
                        .padding(horizontal = 6.dp, vertical = 6.dp)
                ) {
                    Box(
                        modifier = Modifier
                            .size(8.dp)
                            .clip(CircleShape)
                            .background(if (state.sessionsError == null) wb.live else wb.danger)
                    )
                    Spacer(Modifier.width(8.dp))
                    Column(modifier = Modifier.weight(1f, fill = false)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(
                                text = state.hostName.ifBlank { conn?.host.orEmpty() },
                                color = wb.inkPrimary,
                                fontSize = 15.sp,
                                fontWeight = FontWeight.SemiBold,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f, fill = false)
                            )
                            Spacer(Modifier.width(4.dp))
                            Icon(
                                imageVector = CmdIcons.ChevronDown,
                                contentDescription = "Switch PC",
                                tint = wb.inkSecondary,
                                modifier = Modifier.size(15.dp)
                            )
                        }
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(5.dp)
                        ) {
                            Text(
                                text = routeBadge,
                                color = routeColor,
                                fontSize = 11.sp,
                                fontWeight = FontWeight.SemiBold,
                                maxLines = 1
                            )
                            if (userBadge.isNotBlank()) {
                                val badgeMod = if (onSwitchWindowsUser != null) {
                                    Modifier
                                        .clip(RoundedCornerShape(6.dp))
                                        .background(wb.accentMuted)
                                        .clickable { onSwitchWindowsUser() }
                                        .padding(horizontal = 5.dp, vertical = 1.dp)
                                } else Modifier
                                Text(
                                    text = userBadge,
                                    color = wb.accentText,
                                    fontSize = 10.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = badgeMod
                                )
                            } else if (subtitleMeta != null) {
                                Text(
                                    text = "- $subtitleMeta",
                                    color = wb.inkSecondary,
                                    fontSize = 11.sp,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis
                                )
                            }
                        }
                    }
                }

                DropdownMenu(
                    expanded = showLaptopMenu,
                    onDismissRequest = { showLaptopMenu = false },
                    containerColor = wb.surface
                ) {
                    groupedLaptops.forEach { (groupName, devices) ->
                        if (groupedLaptops.size > 1) {
                            Text(
                                text = groupName.uppercase(),
                                color = wb.inkSecondary,
                                fontSize = 10.sp,
                                fontWeight = FontWeight.SemiBold,
                                modifier = Modifier.padding(horizontal = 14.dp, vertical = 4.dp)
                            )
                        }
                        devices.forEach { laptop ->
                            val isCurrent = (state.hostName.isNotBlank() && (
                                laptop.displayName.equals(state.hostName, ignoreCase = true) ||
                                    laptop.name.equals(state.hostName, ignoreCase = true)
                                )) || (conn?.irohNodeId?.isNotBlank() == true && conn.irohNodeId == laptop.irohNodeId)
                            DropdownMenuItem(
                                text = {
                                    Column {
                                        Text(
                                            text = buildString {
                                                if (laptop.isFavorite) append("* ")
                                                append(laptop.displayName)
                                                if (isCurrent) append(" (Active)")
                                            },
                                            color = if (isCurrent) wb.accentText else wb.inkPrimary,
                                            fontWeight = if (isCurrent) FontWeight.SemiBold else FontWeight.Normal,
                                            fontSize = 14.sp
                                        )
                                        val sub = buildList {
                                            if (laptop.hasIroh) add("Iroh")
                                            if (laptop.lanIp.isNotBlank()) add(laptop.lanIp)
                                            if (laptop.tailscaleIp.isNotBlank()) add("TS ${laptop.tailscaleIp}")
                                        }.joinToString(" | ")
                                        Text(
                                            text = sub.ifBlank { laptop.primaryHost },
                                            color = wb.inkSecondary,
                                            fontFamily = FontFamily.Monospace,
                                            fontSize = 11.sp
                                        )
                                    }
                                },
                                onClick = {
                                    showLaptopMenu = false
                                    if (!isCurrent) onSwitchLaptop(laptop)
                                }
                            )
                        }
                    }
                    if (state.savedLaptops.isNotEmpty()) {
                        HorizontalDivider(color = wb.border)
                    }
                    if (onSwitchWindowsUser != null) {
                        DropdownMenuItem(
                            text = {
                                Text(
                                    text = if (userBadge.isNotBlank()) "Windows User ($userBadge)" else "Switch Windows User",
                                    color = wb.inkPrimary,
                                    fontWeight = FontWeight.Medium,
                                    fontSize = 14.sp
                                )
                            },
                            onClick = {
                                showLaptopMenu = false
                                onSwitchWindowsUser()
                            }
                        )
                    }
                    DropdownMenuItem(
                        text = {
                            Text(
                                text = "Switch / All PCs",
                                color = wb.accentText,
                                fontWeight = FontWeight.Medium,
                                fontSize = 14.sp
                            )
                        },
                        onClick = {
                            showLaptopMenu = false
                            onAddLaptop()
                        }
                    )
                    DropdownMenuItem(
                        text = {
                            Text(
                                text = "Disconnect PC",
                                color = wb.danger,
                                fontSize = 14.sp
                            )
                        },
                        onClick = {
                            showLaptopMenu = false
                            onDisconnect()
                        }
                    )
                }
            }

            Row(verticalAlignment = Alignment.CenterVertically) {
                extraActions?.invoke(this)
                if (onRefresh != null) {
                    IconButton(onClick = onRefresh, modifier = Modifier.size(44.dp)) {
                        Icon(CmdIcons.Refresh, "Refresh", tint = wb.inkSecondary, modifier = Modifier.size(19.dp))
                    }
                }
                IconButton(onClick = onToggleTheme, modifier = Modifier.size(44.dp)) {
                    Icon(
                        imageVector = if (wb.isDark) CmdIcons.Sun else CmdIcons.Moon,
                        contentDescription = "Toggle theme",
                        tint = wb.inkSecondary,
                        modifier = Modifier.size(19.dp)
                    )
                }
                if (showDisconnectIcon) {
                    IconButton(onClick = onDisconnect, modifier = Modifier.size(44.dp)) {
                        Icon(CmdIcons.Disconnect, "Disconnect", tint = wb.inkSecondary, modifier = Modifier.size(19.dp))
                    }
                }
            }
        }
        HorizontalDivider(thickness = 0.5.dp, color = wb.border.copy(alpha = 0.7f))
    }
}

@Composable
internal fun FilterTab(
    label: String,
    selected: Boolean,
    onClick: () -> Unit
) {
    val wb = LocalWorkbench.current
    Box(
        modifier = Modifier
            .height(40.dp)
            .clip(RoundedCornerShape(20.dp))
            .background(if (selected) wb.accentMuted else wb.surfaceAlt)
            .clickable(onClick = onClick)
            .padding(horizontal = 14.dp),
        contentAlignment = Alignment.Center
    ) {
        Text(
            text = label,
            color = if (selected) wb.accentText else wb.inkSecondary,
            fontSize = 12.sp,
            fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium
        )
    }
}

@Composable
internal fun SectionLabel(text: String) {
    val wb = LocalWorkbench.current
    Text(
        text = text,
        color = wb.inkSecondary,
        fontSize = 12.sp,
        fontWeight = FontWeight.SemiBold,
        modifier = Modifier.padding(top = 6.dp, bottom = 2.dp)
    )
}
