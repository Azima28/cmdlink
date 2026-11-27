package com.cmdlink.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.cmdlink.app.data.DeviceRuntimeStatus
import com.cmdlink.app.data.ProbeStatus
import com.cmdlink.app.data.SavedLaptop

@Composable
internal fun DeviceCard(
    laptop: SavedLaptop,
    groupName: String,
    runtimeStatus: DeviceRuntimeStatus?,
    enabled: Boolean,
    onConnect: () -> Unit,
    onDirectScreen: () -> Unit,
    onDirectTerminal: () -> Unit,
    onDirectFiles: () -> Unit,
    onToggleFavorite: () -> Unit,
    onEdit: () -> Unit,
    onShowInfo: () -> Unit,
    onRemove: () -> Unit
) {
    val wb = LocalWorkbench.current
    var showMenu by remember { mutableStateOf(false) }

    val status = runtimeStatus?.status ?: ProbeStatus.UNKNOWN
    val isOnline = status.isOnline
    val msText = if ((runtimeStatus?.latencyMs ?: -1L) > 0L) " - ${runtimeStatus!!.latencyMs} ms" else ""
    val (dotColor, statusLabel, statusInk) = when (status) {
        ProbeStatus.ONLINE_IROH_DIRECT -> Triple(
            wb.live,
            if (runtimeStatus?.irohPathKind.equals("lan", true)) "Online$msText" else "Direct P2P$msText",
            wb.liveText
        )
        ProbeStatus.ONLINE_IROH_RELAY -> Triple(wb.accent, "Relay$msText", wb.accentText)
        ProbeStatus.ONLINE_IROH -> Triple(wb.live, "Online$msText", wb.liveText)
        ProbeStatus.ONLINE_LAN -> Triple(wb.live, "Online$msText", wb.liveText)
        ProbeStatus.ONLINE_TAILSCALE -> Triple(wb.info, "Tailscale$msText", wb.info)
        ProbeStatus.CHECKING -> Triple(wb.accent, "Checking...", wb.accentText)
        ProbeStatus.OFFLINE -> Triple(wb.inkSecondary.copy(alpha = 0.45f), "Offline", wb.inkSecondary)
        ProbeStatus.UNKNOWN -> Triple(wb.inkSecondary.copy(alpha = 0.45f), "Ready", wb.inkSecondary)
    }

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 72.dp)
            .clip(RoundedCornerShape(16.dp))
            .background(wb.surface)
            .clickable(enabled = enabled, onClick = onConnect)
            .padding(start = 14.dp, top = 12.dp, bottom = 12.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        Box(modifier = Modifier.size(44.dp)) {
            Box(
                modifier = Modifier
                    .size(44.dp)
                    .clip(RoundedCornerShape(12.dp))
                    .background(if (isOnline) wb.accentMuted else wb.surfaceAlt),
                contentAlignment = Alignment.Center
            ) {
                Icon(
                    imageVector = CmdIcons.Laptop,
                    contentDescription = null,
                    tint = if (isOnline) wb.accentText else wb.inkSecondary,
                    modifier = Modifier.size(21.dp)
                )
            }
            Box(
                modifier = Modifier
                    .size(12.dp)
                    .align(Alignment.BottomEnd)
                    .clip(CircleShape)
                    .background(wb.surface)
                    .padding(1.dp)
                    .clip(CircleShape)
                    .background(dotColor)
            )
        }

        Spacer(Modifier.width(12.dp))

        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(3.dp)
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp)
            ) {
                Text(
                    text = laptop.displayName,
                    color = wb.inkPrimary,
                    fontSize = 15.sp,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false)
                )
                if (laptop.isFavorite) {
                    Icon(
                        imageVector = CmdIcons.StarFilled,
                        contentDescription = "Favorite",
                        tint = wb.accentText,
                        modifier = Modifier.size(13.dp)
                    )
                }
            }
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                Text(
                    text = statusLabel,
                    color = statusInk,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.Medium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false)
                )
                if (groupName.isNotBlank() && !groupName.equals("General", ignoreCase = true)) {
                    Box(
                        modifier = Modifier
                            .clip(RoundedCornerShape(6.dp))
                            .background(wb.surfaceAlt)
                            .padding(horizontal = 7.dp, vertical = 2.dp)
                    ) {
                        Text(
                            text = groupName,
                            color = wb.inkSecondary,
                            fontSize = 10.sp,
                            fontWeight = FontWeight.Medium,
                            maxLines = 1
                        )
                    }
                }
            }
        }

        Icon(
            imageVector = CmdIcons.ChevronRight,
            contentDescription = null,
            tint = wb.inkSecondary.copy(alpha = 0.7f),
            modifier = Modifier.size(18.dp)
        )

        Box {
            IconButton(
                onClick = { showMenu = true },
                modifier = Modifier.size(48.dp)
            ) {
                Icon(
                    imageVector = CmdIcons.More,
                    contentDescription = "Options for ${laptop.displayName}",
                    tint = wb.inkSecondary,
                    modifier = Modifier.size(18.dp)
                )
            }
            DropdownMenu(
                expanded = showMenu,
                onDismissRequest = { showMenu = false },
                containerColor = wb.surface
            ) {
                DropdownMenuItem(
                    text = { Text("Open Device Hub", color = wb.accentText, fontWeight = FontWeight.SemiBold) },
                    onClick = { showMenu = false; onConnect() }
                )
                DropdownMenuItem(
                    text = { Text("Direct Remote Desktop", color = wb.inkPrimary) },
                    onClick = { showMenu = false; onDirectScreen() }
                )
                DropdownMenuItem(
                    text = { Text("Direct Terminal", color = wb.inkPrimary) },
                    onClick = { showMenu = false; onDirectTerminal() }
                )
                DropdownMenuItem(
                    text = { Text("Direct Files", color = wb.inkPrimary) },
                    onClick = { showMenu = false; onDirectFiles() }
                )
                HorizontalDivider(color = wb.border)
                DropdownMenuItem(
                    text = { Text(if (laptop.isFavorite) "Remove Favorite" else "Add to Favorites", color = wb.inkPrimary) },
                    onClick = { showMenu = false; onToggleFavorite() }
                )
                DropdownMenuItem(
                    text = { Text("Rename & Group", color = wb.inkPrimary) },
                    onClick = { showMenu = false; onEdit() }
                )
                DropdownMenuItem(
                    text = { Text("Connection Details", color = wb.inkPrimary) },
                    onClick = { showMenu = false; onShowInfo() }
                )
                HorizontalDivider(color = wb.border)
                DropdownMenuItem(
                    text = { Text("Remove PC", color = wb.danger) },
                    onClick = { showMenu = false; onRemove() }
                )
            }
        }
    }
}
