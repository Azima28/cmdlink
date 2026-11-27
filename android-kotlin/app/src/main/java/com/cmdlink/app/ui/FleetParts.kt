package com.cmdlink.app.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.cmdlink.app.data.DiscoveredHost

@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun GroupFilterChip(
    label: String,
    selected: Boolean,
    onClick: () -> Unit,
    onLongClick: () -> Unit
) {
    val wb = LocalWorkbench.current
    Box(
        modifier = Modifier
            .height(44.dp)
            .clip(RoundedCornerShape(22.dp))
            .background(if (selected) wb.accent else wb.surfaceAlt)
            .combinedClickable(onClick = onClick, onLongClick = onLongClick)
            .padding(horizontal = 16.dp),
        contentAlignment = Alignment.Center
    ) {
        Text(
            text = label,
            color = if (selected) wb.onAccent else wb.inkPrimary,
            fontSize = 13.sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1
        )
    }
}

@Composable
internal fun WelcomeOnboardingCard(
    connecting: Boolean,
    onScanQr: () -> Unit,
    onMoreOptions: () -> Unit
) {
    val wb = LocalWorkbench.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(18.dp))
            .background(wb.surface)
            .padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp)
    ) {
        Box(
            modifier = Modifier
                .size(48.dp)
                .clip(RoundedCornerShape(14.dp))
                .background(wb.accentMuted),
            contentAlignment = Alignment.Center
        ) {
            Icon(CmdIcons.Laptop, null, tint = wb.accentText, modifier = Modifier.size(24.dp))
        }

        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(
                text = "Connect your first Windows PC",
                color = wb.inkPrimary,
                fontSize = 18.sp,
                fontWeight = FontWeight.SemiBold
            )
            Text(
                text = "Open cmdlink.exe on your PC to show a QR code, then scan it here to access Remote Desktop, Terminals, and Files securely.",
                color = wb.inkSecondary,
                fontSize = 13.sp,
                lineHeight = 19.sp
            )
        }

        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Button(
                onClick = onScanQr,
                enabled = !connecting,
                shape = RoundedCornerShape(14.dp),
                colors = ButtonDefaults.buttonColors(containerColor = wb.accent, contentColor = wb.onAccent),
                modifier = Modifier.fillMaxWidth().height(50.dp)
            ) {
                Icon(CmdIcons.QrScan, null, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(8.dp))
                Text("Scan QR from PC", fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
            }
            OutlinedButton(
                onClick = onMoreOptions,
                enabled = !connecting,
                shape = RoundedCornerShape(14.dp),
                border = BorderStroke(1.dp, wb.borderInteractive),
                modifier = Modifier.fillMaxWidth().height(46.dp)
            ) {
                Text("Other ways to connect", color = wb.inkPrimary, fontSize = 13.sp, fontWeight = FontWeight.Medium)
            }
        }
    }
}

@Composable
internal fun AddDeviceSheetContent(
    state: AppUiState,
    initialShowManual: Boolean = false,
    onScanQr: () -> Unit,
    onPasteLink: () -> Unit,
    onScanWifi: () -> Unit,
    onPickNearby: (ip: String, port: Int, name: String) -> Unit,
    onHostChange: (String) -> Unit,
    onPortChange: (String) -> Unit,
    onPinChange: (String) -> Unit,
    onConnectManual: () -> Unit
) {
    val wb = LocalWorkbench.current
    var showManual by remember(initialShowManual) { mutableStateOf(initialShowManual) }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .navigationBarsPadding()
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp)
    ) {
        Text("Add Windows PC", color = wb.inkPrimary, fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
        Text(
            text = "Run cmdlink.exe on your Windows PC and choose how to pair.",
            color = wb.inkSecondary,
            fontSize = 13.sp
        )

        AddOptionTile(
            icon = CmdIcons.QrScan,
            title = "Scan QR Code",
            subtitle = "Fastest setup. Works over Wi-Fi and mobile data.",
            highlighted = true,
            enabled = !state.connecting,
            onClick = onScanQr
        )

        AddOptionTile(
            icon = CmdIcons.WifiScan,
            title = if (state.scanningWifi) "Scanning local Wi-Fi..." else "Find Nearby on Wi-Fi",
            subtitle = "Automatically locate PCs running CmdLink on this network.",
            highlighted = false,
            busy = state.scanningWifi,
            enabled = !state.scanningWifi && !state.connecting,
            onClick = onScanWifi
        )

        if (state.discoveredHosts.isNotEmpty()) {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                state.discoveredHosts.forEach { host ->
                    NearbyHostCard(host, state.hostInput) { pickedIp ->
                        onPickNearby(pickedIp, host.port, host.name)
                        showManual = true
                    }
                }
            }
        }

        AddOptionTile(
            icon = CmdIcons.LinkPaste,
            title = "Paste Pair Link",
            subtitle = "Use a cmdlink:// link copied from your PC.",
            highlighted = false,
            enabled = !state.connecting,
            onClick = onPasteLink
        )

        AddOptionTile(
            icon = CmdIcons.Terminal,
            title = if (showManual) "Hide Manual IP & PIN" else "Manual IP & PIN",
            subtitle = "Connect by typing IP address, port, and 6-digit PIN.",
            highlighted = false,
            enabled = !state.connecting,
            onClick = { showManual = !showManual }
        )

        if (showManual) {
            ManualHostCard(
                hostInput = state.hostInput,
                portInput = state.portInput,
                pinInput = state.pinInput,
                connecting = state.connecting,
                onHostChange = onHostChange,
                onPortChange = onPortChange,
                onPinChange = onPinChange,
                onConnect = onConnectManual
            )
        }

        Spacer(Modifier.height(6.dp))
    }
}

@Composable
private fun AddOptionTile(
    icon: ImageVector,
    title: String,
    subtitle: String,
    highlighted: Boolean,
    busy: Boolean = false,
    enabled: Boolean = true,
    onClick: () -> Unit
) {
    val wb = LocalWorkbench.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(if (highlighted) wb.accent else wb.surfaceAlt)
            .clickable(enabled = enabled, onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        Box(
            modifier = Modifier
                .size(40.dp)
                .clip(RoundedCornerShape(10.dp))
                .background(if (highlighted) wb.onAccent.copy(alpha = 0.16f) else wb.surface),
            contentAlignment = Alignment.Center
        ) {
            if (busy) {
                CircularProgressIndicator(modifier = Modifier.size(18.dp), strokeWidth = 2.dp, color = wb.accentText)
            } else {
                Icon(icon, null, tint = if (highlighted) wb.onAccent else wb.accentText, modifier = Modifier.size(20.dp))
            }
        }
        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                text = title,
                color = if (highlighted) wb.onAccent else wb.inkPrimary,
                fontSize = 14.sp,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis
            )
            Text(
                text = subtitle,
                color = if (highlighted) wb.onAccent.copy(alpha = 0.85f) else wb.inkSecondary,
                fontSize = 12.sp,
                lineHeight = 16.sp
            )
        }
    }
}

@Composable
internal fun NearbyHostCard(
    host: DiscoveredHost,
    selectedIp: String,
    onPickIp: (String) -> Unit
) {
    val wb = LocalWorkbench.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(wb.canvas)
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp)
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            Text(host.name, color = wb.inkPrimary, fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
            if (host.irohNodeId.isNotBlank()) {
                Text("Direct P2P ready", color = wb.liveText, fontSize = 11.sp, fontWeight = FontWeight.Medium)
            }
        }
        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (host.ip.isNotBlank()) {
                NearbyAddrChip("Wi-Fi", host.ip, selectedIp == host.ip, Modifier.weight(1f)) { onPickIp(host.ip) }
            }
            if (host.tailscaleIp.isNotBlank()) {
                NearbyAddrChip("Tailscale", host.tailscaleIp, selectedIp == host.tailscaleIp, Modifier.weight(1f)) {
                    onPickIp(host.tailscaleIp)
                }
            }
        }
    }
}

@Composable
private fun NearbyAddrChip(label: String, addr: String, selected: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val wb = LocalWorkbench.current
    Column(
        modifier = modifier
            .heightIn(min = 54.dp)
            .clip(RoundedCornerShape(10.dp))
            .background(if (selected) wb.accentMuted else wb.surfaceAlt)
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterVertically)
    ) {
        Text(label, color = if (selected) wb.accentText else wb.inkSecondary, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
        Text(addr, color = wb.inkPrimary, fontFamily = FontFamily.Monospace, fontSize = 12.sp, maxLines = 1)
    }
}

@Composable
internal fun ManualHostCard(
    hostInput: String,
    portInput: String,
    pinInput: String,
    connecting: Boolean,
    onHostChange: (String) -> Unit,
    onPortChange: (String) -> Unit,
    onPinChange: (String) -> Unit,
    onConnect: () -> Unit
) {
    val wb = LocalWorkbench.current
    val fc = OutlinedTextFieldDefaults.colors(
        focusedBorderColor = wb.accent, unfocusedBorderColor = wb.borderInteractive,
        focusedTextColor = wb.inkPrimary, unfocusedTextColor = wb.inkPrimary,
        focusedLabelColor = wb.accentText, unfocusedLabelColor = wb.inkSecondary, cursorColor = wb.accent
    )
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(wb.canvas)
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp)
    ) {
        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedTextField(
                value = hostInput, onValueChange = onHostChange, label = { Text("IP Address") },
                singleLine = true, shape = RoundedCornerShape(10.dp), colors = fc,
                textStyle = TextStyle(fontFamily = FontFamily.Monospace),
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Next),
                modifier = Modifier.weight(1f)
            )
            OutlinedTextField(
                value = portInput, onValueChange = onPortChange, label = { Text("Port") },
                singleLine = true, shape = RoundedCornerShape(10.dp), colors = fc,
                textStyle = TextStyle(fontFamily = FontFamily.Monospace),
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Next),
                modifier = Modifier.width(86.dp)
            )
        }
        OutlinedTextField(
            value = pinInput, onValueChange = onPinChange, label = { Text("6-Digit PIN") },
            singleLine = true, shape = RoundedCornerShape(10.dp), colors = fc,
            textStyle = TextStyle(fontFamily = FontFamily.Monospace, fontSize = 16.sp, letterSpacing = 2.sp),
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { onConnect() }),
            modifier = Modifier.fillMaxWidth()
        )
        Button(
            onClick = onConnect, enabled = !connecting, shape = RoundedCornerShape(12.dp),
            colors = ButtonDefaults.buttonColors(containerColor = wb.accent, contentColor = wb.onAccent),
            modifier = Modifier.fillMaxWidth().height(48.dp)
        ) { Text("Connect", fontWeight = FontWeight.SemiBold, fontSize = 14.sp) }
    }
}
