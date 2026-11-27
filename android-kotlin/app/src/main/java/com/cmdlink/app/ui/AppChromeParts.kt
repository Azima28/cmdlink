package com.cmdlink.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.cmdlink.app.data.ParsedPairLink

@Composable
internal fun WorkspaceBottomNavBar(
    screen: AppScreen,
    transferActiveCount: Int,
    activeShellCount: Int,
    onSelectHub: () -> Unit,
    onSelectScreen: () -> Unit,
    onSelectFiles: () -> Unit,
    onSelectTerminal: () -> Unit
) {
    val wb = LocalWorkbench.current
    HorizontalDivider(thickness = 0.5.dp, color = wb.border.copy(alpha = 0.7f))
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .background(wb.surface)
            .navigationBarsPadding()
            .height(62.dp)
            .padding(horizontal = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceEvenly
    ) {
        BottomNavTab("Hub", CmdIcons.Hub, screen == AppScreen.DEVICE_HUB, 0, Modifier.weight(1f), onSelectHub)
        BottomNavTab("Screen", CmdIcons.Monitor, screen == AppScreen.SCREEN_PREVIEW || screen == AppScreen.REMOTE_SCREEN, 0, Modifier.weight(1f), onSelectScreen)
        BottomNavTab("Files", CmdIcons.Folder, screen == AppScreen.FILES, transferActiveCount, Modifier.weight(1f), onSelectFiles)
        BottomNavTab("Terminal", CmdIcons.Terminal, screen == AppScreen.TERMINAL, activeShellCount, Modifier.weight(1f), onSelectTerminal)
    }
}

@Composable
private fun BottomNavTab(
    label: String,
    icon: ImageVector,
    selected: Boolean,
    badgeCount: Int,
    modifier: Modifier = Modifier,
    onClick: () -> Unit
) {
    val wb = LocalWorkbench.current
    val interaction = remember { MutableInteractionSource() }
    Column(
        modifier = modifier
            .fillMaxHeight()
            .clickable(interactionSource = interaction, indication = null, onClick = onClick),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center
    ) {
        Box(
            modifier = Modifier
                .width(56.dp)
                .height(30.dp)
                .clip(RoundedCornerShape(15.dp))
                .background(if (selected) wb.accentMuted else Color.Transparent),
            contentAlignment = Alignment.Center
        ) {
            Icon(
                imageVector = icon,
                contentDescription = label,
                tint = if (selected) wb.accentText else wb.inkSecondary,
                modifier = Modifier.size(19.dp)
            )
            if (badgeCount > 0) {
                Box(
                    modifier = Modifier
                        .align(Alignment.TopEnd)
                        .offset(x = (-1).dp, y = 1.dp)
                        .clip(RoundedCornerShape(6.dp))
                        .background(if (selected) wb.accent else wb.live)
                        .padding(horizontal = 4.dp, vertical = 0.5.dp),
                    contentAlignment = Alignment.Center
                ) {
                    Text(
                        text = if (badgeCount > 9) "9+" else badgeCount.toString(),
                        color = Color.White,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 9.sp,
                        fontWeight = FontWeight.Bold
                    )
                }
            }
        }
        Spacer(Modifier.height(2.dp))
        Text(
            text = label,
            color = if (selected) wb.accentText else wb.inkSecondary,
            fontSize = 11.sp,
            fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis
        )
    }
}

@Composable
internal fun ExternalPairConfirmDialog(
    info: ParsedPairLink,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit
) {
    val wb = LocalWorkbench.current
    val truncatedIroh = when {
        info.irohNodeId.isBlank() -> "None"
        info.irohNodeId.length > 20 -> "${info.irohNodeId.take(10)}...${info.irohNodeId.takeLast(6)}"
        else -> info.irohNodeId
    }
    val addressSummary = buildList {
        if (info.lanIp.isNotBlank()) add("LAN ${info.lanIp}")
        if (info.tailscaleIp.isNotBlank()) add("TS ${info.tailscaleIp}")
    }.joinToString(" / ").ifBlank { "None" }

    AlertDialog(
        onDismissRequest = onDismiss, containerColor = wb.surface, titleContentColor = wb.inkPrimary, textContentColor = wb.inkSecondary,
        title = { Text("Confirm Pairing Link?", fontSize = 17.sp, fontWeight = FontWeight.SemiBold) },
        text = {
            Column(modifier = Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("An external link wants to pair and connect to:", fontSize = 13.sp, color = wb.inkSecondary)
                PairField("Host Name", info.name, wb)
                PairField("Iroh ID", truncatedIroh, wb)
                PairField("LAN / Tailscale IP", addressSummary, wb)
                PairField("Port", info.port.toString(), wb)
            }
        },
        confirmButton = {
            Button(onClick = onConfirm, colors = ButtonDefaults.buttonColors(containerColor = wb.accent, contentColor = wb.onAccent), shape = RoundedCornerShape(10.dp)) {
                Text("Pair & Connect", fontWeight = FontWeight.SemiBold)
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel", color = wb.inkSecondary) } }
    )
}

@Composable
private fun PairField(label: String, value: String, wb: WorkbenchColors) {
    Column {
        Text(label, color = wb.inkSecondary, fontSize = 11.sp)
        Text(value, color = wb.inkPrimary, fontFamily = FontFamily.Monospace, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
