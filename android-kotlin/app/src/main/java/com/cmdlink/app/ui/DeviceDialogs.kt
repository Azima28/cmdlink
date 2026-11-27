package com.cmdlink.app.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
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
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.cmdlink.app.data.DeviceGroup
import com.cmdlink.app.data.DeviceRuntimeStatus
import com.cmdlink.app.data.SavedLaptop

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun EditDeviceDialog(
    laptop: SavedLaptop,
    groups: List<DeviceGroup>,
    onSave: (alias: String, groupId: String, isFavorite: Boolean, notes: String) -> Unit,
    onDismiss: () -> Unit
) {
    val wb = LocalWorkbench.current
    var alias by remember(laptop.id) { mutableStateOf(laptop.alias) }
    var groupId by remember(laptop.id) { mutableStateOf(laptop.groupId) }
    var isFavorite by remember(laptop.id) { mutableStateOf(laptop.isFavorite) }
    var notes by remember(laptop.id) { mutableStateOf(laptop.notes) }

    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = wb.surface,
        titleContentColor = wb.inkPrimary,
        title = { Text("Edit ${laptop.name}", fontSize = 17.sp, fontWeight = FontWeight.SemiBold) },
        text = {
            Column(modifier = Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedTextField(
                    value = alias, onValueChange = { alias = it }, label = { Text("Display Alias") },
                    placeholder = { Text(laptop.name) }, singleLine = true, colors = deviceFieldColors(wb), modifier = Modifier.fillMaxWidth()
                )
                Text("Group", color = wb.inkSecondary, fontSize = 12.sp, fontWeight = FontWeight.Medium)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    groups.forEach { grp ->
                        val active = grp.id == groupId
                        Box(
                            modifier = Modifier
                                .heightIn(min = 44.dp)
                                .clip(RoundedCornerShape(6.dp))
                                .background(if (active) wb.accent else wb.surfaceAlt)
                                .border(1.dp, if (active) wb.accent else wb.borderInteractive, RoundedCornerShape(6.dp))
                                .clickable { groupId = grp.id }
                                .padding(horizontal = 12.dp, vertical = 10.dp),
                            contentAlignment = Alignment.Center
                        ) { Text(grp.name, color = if (active) wb.onAccent else wb.inkPrimary, fontSize = 12.sp, fontWeight = FontWeight.SemiBold) }
                    }
                }
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = 44.dp)
                        .clip(RoundedCornerShape(6.dp))
                        .background(wb.surfaceAlt)
                        .border(1.dp, if (isFavorite) wb.accent else wb.border, RoundedCornerShape(6.dp))
                        .clickable { isFavorite = !isFavorite }
                        .padding(horizontal = 12.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween
                ) {
                    Text("Pin as Favorite", color = wb.inkPrimary, fontSize = 13.sp)
                    Icon(if (isFavorite) CmdIcons.StarFilled else CmdIcons.Star, null, tint = if (isFavorite) wb.accentText else wb.inkSecondary, modifier = Modifier.size(18.dp))
                }
                OutlinedTextField(
                    value = notes, onValueChange = { notes = it }, label = { Text("Notes") },
                    placeholder = { Text("Office workstation, build server...") }, maxLines = 3, colors = deviceFieldColors(wb), modifier = Modifier.fillMaxWidth()
                )
            }
        },
        confirmButton = {
            Button(
                onClick = { onSave(alias, groupId, isFavorite, notes) },
                colors = ButtonDefaults.buttonColors(containerColor = wb.accent, contentColor = wb.onAccent),
                shape = RoundedCornerShape(6.dp)
            ) { Text("Save", fontWeight = FontWeight.SemiBold) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel", color = wb.inkSecondary) } }
    )
}

@Composable
internal fun DeviceInfoDialog(
    laptop: SavedLaptop,
    runtimeStatus: DeviceRuntimeStatus?,
    groupName: String,
    onCopy: (label: String, value: String) -> Unit,
    onDismiss: () -> Unit
) {
    val wb = LocalWorkbench.current
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = wb.surface,
        titleContentColor = wb.inkPrimary,
        title = { Text(laptop.displayName, fontSize = 17.sp, fontWeight = FontWeight.SemiBold) },
        text = {
            Column(modifier = Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                InfoKV("Hostname", laptop.name, wb)
                InfoKV("Group", groupName, wb)
                InfoKV("Iroh Node ID", laptop.irohNodeId.ifBlank { "Not paired" }, wb, onCopy = {
                    if (laptop.irohNodeId.isNotBlank()) onCopy("Iroh Node ID", laptop.irohNodeId)
                })
                if (laptop.irohRelayUrl.isNotBlank()) InfoKV("Iroh Relay", laptop.irohRelayUrl, wb)
                InfoKV("Wi-Fi LAN IP", laptop.lanIp.ifBlank { "Unavailable" }, wb)
                InfoKV("Tailscale IP", laptop.tailscaleIp.ifBlank { "Unavailable" }, wb)
                InfoKV("Port", laptop.port.toString(), wb)
                InfoKV("Live Status", runtimeStatus?.routeLabel?.ifBlank { "Unknown" } ?: "Not checked", wb)
                if (!runtimeStatus?.tailscaleStatus.isNullOrBlank()) InfoKV("Host Tailscale", runtimeStatus!!.tailscaleStatus, wb)
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text("Close", color = wb.accentText, fontWeight = FontWeight.SemiBold) } }
    )
}

@Composable
internal fun ConfirmRemoveDeviceDialog(laptop: SavedLaptop, onConfirm: () -> Unit, onDismiss: () -> Unit) {
    val wb = LocalWorkbench.current
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = wb.surface,
        titleContentColor = wb.inkPrimary,
        textContentColor = wb.inkSecondary,
        title = { Text("Remove Device?") },
        text = { Text("Remove \"${laptop.displayName}\" from your saved fleet? You can pair it again anytime.") },
        confirmButton = {
            Button(
                onClick = onConfirm,
                colors = ButtonDefaults.buttonColors(containerColor = if (wb.isDark) Color(0xFFDC2626) else wb.danger, contentColor = Color.White),
                shape = RoundedCornerShape(6.dp)
            ) { Text("Remove", fontWeight = FontWeight.SemiBold) }
        },
        dismissButton = { OutlinedButton(onClick = onDismiss, border = BorderStroke(1.dp, wb.borderInteractive)) { Text("Cancel", color = wb.inkPrimary) } }
    )
}

@Composable
private fun InfoKV(label: String, value: String, wb: WorkbenchColors, onCopy: (() -> Unit)? = null) {
    Row(modifier = Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween) {
        Column(modifier = Modifier.weight(1f)) {
            Text(label, color = wb.inkSecondary, fontSize = 11.sp)
            Text(value, color = wb.inkPrimary, fontFamily = FontFamily.Monospace, fontSize = 12.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
        if (onCopy != null) {
            Spacer(Modifier.width(8.dp))
            IconButton(onClick = onCopy, modifier = Modifier.size(44.dp)) {
                Icon(CmdIcons.Copy, "Copy $label", tint = wb.accentText, modifier = Modifier.size(16.dp))
            }
        }
    }
}

@Composable
private fun deviceFieldColors(wb: WorkbenchColors) = OutlinedTextFieldDefaults.colors(
    focusedBorderColor = wb.accent, unfocusedBorderColor = wb.borderInteractive,
    focusedTextColor = wb.inkPrimary, unfocusedTextColor = wb.inkPrimary,
    focusedLabelColor = wb.accentText, unfocusedLabelColor = wb.inkSecondary, cursorColor = wb.accent
)
