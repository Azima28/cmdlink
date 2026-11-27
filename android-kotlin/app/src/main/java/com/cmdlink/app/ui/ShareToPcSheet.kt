package com.cmdlink.app.ui

import android.net.Uri
import androidx.compose.foundation.BorderStroke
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
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedButton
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
import com.cmdlink.app.data.ProbeStatus
import com.cmdlink.app.data.ResolvedLocalFile
import com.cmdlink.app.data.SavedLaptop

@Composable
internal fun ShareToPcSheetContent(
    state: AppUiState,
    sharedUris: List<Uri>,
    resolveFileInfo: (Uri) -> ResolvedLocalFile,
    onConfirmSend: (laptop: SavedLaptop?, destPreset: String) -> Unit,
    onPairPc: () -> Unit,
    onDismiss: () -> Unit
) {
    val wb = LocalWorkbench.current
    val resolvedFiles = remember(sharedUris) { sharedUris.map(resolveFileInfo) }
    val totalKnownBytes = remember(resolvedFiles) { resolvedFiles.filter { it.sizeBytes > 0L }.sumOf { it.sizeBytes } }

    val activeLaptop = remember(state.activeConnection, state.savedLaptops, state.hostName) {
        val conn = state.activeConnection ?: return@remember null
        state.savedLaptops.find {
            (conn.irohNodeId.isNotBlank() && it.irohNodeId == conn.irohNodeId) ||
                it.displayName.equals(state.hostName, ignoreCase = true) ||
                it.name.equals(conn.hostName, ignoreCase = true)
        }
    }

    var selectedLaptopId by remember(activeLaptop, state.savedLaptops) {
        mutableStateOf(activeLaptop?.id ?: state.savedLaptops.firstOrNull()?.id.orEmpty())
    }
    val hasActiveCurrentDir = state.activeConnection != null &&
        state.filesState.currentPath.isNotBlank() &&
        (activeLaptop == null || selectedLaptopId == activeLaptop.id)
    var destPreset by remember(hasActiveCurrentDir) {
        mutableStateOf(if (hasActiveCurrentDir) "CURRENT" else "Downloads")
    }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .navigationBarsPadding()
            .padding(horizontal = 18.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Box(
                modifier = Modifier
                    .size(38.dp)
                    .clip(RoundedCornerShape(8.dp))
                    .background(wb.surfaceAlt)
                    .border(1.dp, wb.borderInteractive, RoundedCornerShape(8.dp)),
                contentAlignment = Alignment.Center
            ) {
                Icon(CmdIcons.Upload, null, tint = wb.accentText, modifier = Modifier.size(19.dp))
            }
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = "Send ${resolvedFiles.size} ${if (resolvedFiles.size == 1) "file" else "files"} to PC",
                    color = wb.inkPrimary,
                    fontSize = 17.sp,
                    fontWeight = FontWeight.SemiBold
                )
                if (totalKnownBytes > 0L) {
                    Text(
                        text = "Total ${formatFileSize(totalKnownBytes)}",
                        color = wb.inkSecondary,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 11.sp
                    )
                }
            }
        }

        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(8.dp))
                .background(wb.canvas)
                .border(1.dp, wb.border, RoundedCornerShape(8.dp))
                .padding(10.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp)
        ) {
            resolvedFiles.take(4).forEach { file ->
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    Text(
                        text = file.name,
                        color = wb.inkPrimary,
                        fontSize = 12.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f)
                    )
                    if (file.sizeBytes > 0L) {
                        Spacer(Modifier.width(8.dp))
                        Text(formatFileSize(file.sizeBytes), color = wb.inkSecondary, fontFamily = FontFamily.Monospace, fontSize = 11.sp)
                    }
                }
            }
            if (resolvedFiles.size > 4) {
                Text("+${resolvedFiles.size - 4} more files", color = wb.inkSecondary, fontSize = 11.sp)
            }
        }

        if (state.savedLaptops.isEmpty() && state.activeConnection == null) {
            Text(
                text = "No Windows PC is paired yet. Pair a PC first, then send files directly to it.",
                color = wb.inkSecondary,
                fontSize = 13.sp,
                lineHeight = 19.sp
            )
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedButton(
                    onClick = onDismiss,
                    border = BorderStroke(1.dp, wb.borderInteractive),
                    shape = RoundedCornerShape(8.dp),
                    modifier = Modifier.weight(1f).height(48.dp)
                ) { Text("Cancel", color = wb.inkPrimary) }
                Button(
                    onClick = onPairPc,
                    colors = ButtonDefaults.buttonColors(containerColor = wb.accent, contentColor = wb.onAccent),
                    shape = RoundedCornerShape(8.dp),
                    modifier = Modifier.weight(1.4f).height(48.dp)
                ) { Text("Pair PC", fontWeight = FontWeight.SemiBold) }
            }
        } else {
            Text("Target PC", color = wb.inkSecondary, fontSize = 12.sp, fontWeight = FontWeight.Medium)
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                if (state.savedLaptops.isEmpty() && state.activeConnection != null) {
                    TargetPcRow(
                        name = state.hostName.ifBlank { state.activeConnection.host },
                        sub = "Connected now",
                        online = true,
                        selected = true,
                        onClick = {}
                    )
                } else {
                    state.savedLaptops.forEach { laptop ->
                        val isConnected = activeLaptop?.id == laptop.id
                        val st = state.deviceStatuses[laptop.id]
                        val isOnline = isConnected || st?.status?.isOnline == true
                        val sub = when {
                            isConnected -> "Connected now"
                            st?.status == ProbeStatus.ONLINE_IROH_DIRECT -> "Direct P2P"
                            st?.status == ProbeStatus.ONLINE_IROH_RELAY -> "Relay"
                            st?.status?.isOnline == true -> st.routeLabel
                            else -> "Tap to connect"
                        }
                        TargetPcRow(
                            name = laptop.displayName,
                            sub = sub,
                            online = isOnline,
                            selected = selectedLaptopId == laptop.id,
                            onClick = { selectedLaptopId = laptop.id }
                        )
                    }
                }
            }

            Text("Destination Folder", color = wb.inkSecondary, fontSize = 12.sp, fontWeight = FontWeight.Medium)
            if (hasActiveCurrentDir) {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        DestPresetChip("Current Folder", destPreset == "CURRENT", Modifier.weight(1f)) { destPreset = "CURRENT" }
                        DestPresetChip("Downloads", destPreset == "Downloads", Modifier.weight(1f)) { destPreset = "Downloads" }
                    }
                    Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        DestPresetChip("Desktop", destPreset == "Desktop", Modifier.weight(1f)) { destPreset = "Desktop" }
                        DestPresetChip("Documents", destPreset == "Documents", Modifier.weight(1f)) { destPreset = "Documents" }
                    }
                }
            } else {
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    DestPresetChip("Downloads", destPreset == "Downloads", Modifier.weight(1f)) { destPreset = "Downloads" }
                    DestPresetChip("Desktop", destPreset == "Desktop", Modifier.weight(1f)) { destPreset = "Desktop" }
                    DestPresetChip("Documents", destPreset == "Documents", Modifier.weight(1f)) { destPreset = "Documents" }
                }
            }

            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedButton(
                    onClick = onDismiss,
                    border = BorderStroke(1.dp, wb.borderInteractive),
                    shape = RoundedCornerShape(8.dp),
                    modifier = Modifier.weight(1f).height(48.dp)
                ) { Text("Cancel", color = wb.inkPrimary) }
                Button(
                    onClick = {
                        val picked = state.savedLaptops.find { it.id == selectedLaptopId }
                        onConfirmSend(picked, destPreset)
                    },
                    colors = ButtonDefaults.buttonColors(containerColor = wb.accent, contentColor = wb.onAccent),
                    shape = RoundedCornerShape(8.dp),
                    modifier = Modifier.weight(1.6f).height(48.dp)
                ) { Text("Send to PC", fontWeight = FontWeight.SemiBold) }
            }
        }
        Spacer(Modifier.height(6.dp))
    }
}

@Composable
private fun TargetPcRow(name: String, sub: String, online: Boolean, selected: Boolean, onClick: () -> Unit) {
    val wb = LocalWorkbench.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .clip(RoundedCornerShape(8.dp))
            .background(if (selected) wb.surfaceAlt else wb.canvas)
            .border(1.dp, if (selected) wb.accent else wb.border, RoundedCornerShape(8.dp))
            .clickable(onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp)
    ) {
        Box(modifier = Modifier.size(9.dp).clip(CircleShape).background(if (online) wb.live else wb.inkSecondary))
        Column(modifier = Modifier.weight(1f)) {
            Text(name, color = wb.inkPrimary, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(sub, color = wb.inkSecondary, fontSize = 11.sp, maxLines = 1)
        }
        if (selected) {
            Text("Selected", color = wb.accentText, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
        }
    }
}

@Composable
private fun DestPresetChip(label: String, selected: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val wb = LocalWorkbench.current
    Box(
        modifier = modifier
            .height(44.dp)
            .clip(RoundedCornerShape(6.dp))
            .background(if (selected) wb.accent else wb.surfaceAlt)
            .border(1.dp, if (selected) wb.accent else wb.borderInteractive, RoundedCornerShape(6.dp))
            .clickable(onClick = onClick)
            .padding(horizontal = 6.dp),
        contentAlignment = Alignment.Center
    ) {
        Text(
            text = label,
            color = if (selected) wb.onAccent else wb.inkPrimary,
            fontSize = 12.sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis
        )
    }
}
