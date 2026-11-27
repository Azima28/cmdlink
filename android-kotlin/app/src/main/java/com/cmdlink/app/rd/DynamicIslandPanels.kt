package com.cmdlink.app.rd

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.cmdlink.app.data.DeviceRuntimeStatus
import com.cmdlink.app.data.HostConnection
import com.cmdlink.app.data.ProbeStatus
import com.cmdlink.app.data.SavedLaptop
import com.cmdlink.app.data.SessionInfo
import com.cmdlink.app.data.ShellPreset
import com.cmdlink.app.ui.CmdIcons
import com.cmdlink.app.ui.LocalWorkbench
import java.util.Locale

@Composable
internal fun DynamicIslandMorePanel(
    rdState: RdUiState,
    onSelectScaleMode: (RdScaleMode) -> Unit,
    onSelectPreset: (RdPreset) -> Unit,
    onSetCursorMode: (RdCursorMode) -> Unit,
    onSelectOrientation: (RdOrientationPref) -> Unit,
    onSelectMonitor: (Int) -> Unit,
    onSetPortraitDeck: (Boolean) -> Unit,
    onToggleAutoSizeVirtualDisplay: () -> Unit,
    onToggleAudio: () -> Unit,
    onToggleClipboardSync: () -> Unit,
    onTogglePrivacyScreen: () -> Unit,
    onSendCtrlAltDel: () -> Unit,
    onSendShortcut: (key: String, ctrl: Boolean, alt: Boolean, shift: Boolean, win: Boolean) -> Unit,
    onPasteClipboard: () -> Unit,
    onOpenGestureGuide: () -> Unit,
    onResetZoom: () -> Unit,
    onToggleTheme: () -> Unit,
    onCollapse: () -> Unit,
    onRecenter: () -> Unit,
    onExitRemoteScreen: () -> Unit,
    windowsUserLabel: String = "",
    onSwitchWindowsUser: () -> Unit = {}
) {
    val wb = LocalWorkbench.current
    var telemetryExpanded by remember { mutableStateOf(false) }
    val pathLabel = formatPathLabel(rdState.activePath)
    val resTag = if (rdState.videoWidth > 0 && rdState.videoHeight > 0) "${rdState.videoWidth}x${rdState.videoHeight}" else "${rdState.preset.maxH}p"
    val rateLabel = if (rdState.kbps >= 1000) String.format(Locale.US, "%.1f Mbps", rdState.kbps / 1000f) else "${rdState.kbps} kbps"
    val telemetryLine = "$resTag - ${rdState.fps}fps - $rateLabel - $pathLabel"

    IslandCardShell(maxHeight = 420.dp) {
        Column(
            modifier = Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(9.dp)
        ) {
            Row(
                modifier = Modifier.fillMaxWidth().pointerInput(Unit) { detectTapGestures(onDoubleTap = { onRecenter() }) },
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(rdState.hostName.ifBlank { "Remote Desktop" }, color = ISLAND_INK_PRIMARY, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(if (rdState.connected) "$pathLabel - ${rdState.fps} fps" else "Connecting...", color = ISLAND_INK_SECONDARY, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                if (rdState.zoom > 1.05f) {
                    IslandPill("Reset ${String.format(Locale.US, "%.1fx", rdState.zoom)}", active = false, onClick = onResetZoom)
                }
                IslandIconAction(if (wb.isDark) CmdIcons.Sun else CmdIcons.Moon, "Toggle theme", onToggleTheme)
                IslandIconAction(IslandChevronUpVec, "Collapse panel", onCollapse)
            }

            if (windowsUserLabel.isNotBlank()) {
                Row(
                    modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(ISLAND_SURFACE)
                        .border(1.dp, ISLAND_BORDER_IDLE, RoundedCornerShape(10.dp))
                        .clickable { onCollapse(); onSwitchWindowsUser() }.padding(horizontal = 10.dp, vertical = 7.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween
                ) {
                    Text("User: $windowsUserLabel", color = ISLAND_INK_PRIMARY, fontSize = 11.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                    Text("Switch", color = Color(0xFF60A5FA), fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
                }
            }

            IslandSectionTitle("DISPLAY FIT")
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    IslandPill(RdScaleMode.PHONE_FILL.label, rdState.scaleMode == RdScaleMode.PHONE_FILL, Modifier.weight(1f)) { onSelectScaleMode(RdScaleMode.PHONE_FILL) }
                    IslandPill(RdScaleMode.AUTO_SMART.label, rdState.scaleMode == RdScaleMode.AUTO_SMART, Modifier.weight(1f)) { onSelectScaleMode(RdScaleMode.AUTO_SMART) }
                }
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    IslandPill(RdScaleMode.BEST_FIT.label, rdState.scaleMode == RdScaleMode.BEST_FIT, Modifier.weight(1f)) { onSelectScaleMode(RdScaleMode.BEST_FIT) }
                    IslandPill(RdScaleMode.ORIGINAL_1_TO_1.label, rdState.scaleMode == RdScaleMode.ORIGINAL_1_TO_1, Modifier.weight(1f)) { onSelectScaleMode(RdScaleMode.ORIGINAL_1_TO_1) }
                }
            }

            val vdStatus = when {
                rdState.virtualDisplayActive && rdState.virtualDisplayWidth > 0 && rdState.virtualDisplayHeight > 0 ->
                    "Virtual ${rdState.virtualDisplayWidth}x${rdState.virtualDisplayHeight} Active"
                rdState.virtualDisplayActive && rdState.videoWidth > 0 && rdState.videoHeight > 0 ->
                    "Virtual ${rdState.videoWidth}x${rdState.videoHeight} Active"
                !rdState.virtualDisplaySupported ->
                    rdState.virtualDisplayHint.ifBlank { "Setup Virtual Display in CmdLink PC" }
                rdState.autoSizeVirtualDisplay ->
                    rdState.virtualDisplayHint.ifBlank { "Matches PC display to phone viewport" }
                else -> "Off - using physical PC monitor"
            }
            val vdStatusColor = if (rdState.virtualDisplayActive) ISLAND_LIVE else ISLAND_INK_SECONDARY
            Row(
                modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(ISLAND_SURFACE)
                    .border(1.dp, if (rdState.virtualDisplayActive) ISLAND_LIVE.copy(alpha = 0.45f) else ISLAND_BORDER_IDLE, RoundedCornerShape(12.dp))
                    .clickable(onClick = onToggleAutoSizeVirtualDisplay).padding(horizontal = 10.dp, vertical = 5.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween
            ) {
                Column(modifier = Modifier.weight(1f).padding(end = 8.dp)) {
                    Text("Phone Auto-Size (Virtual Display)", color = ISLAND_INK_PRIMARY, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(vdStatus, color = vdStatusColor, fontSize = 10.sp, lineHeight = 13.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
                }
                Switch(
                    checked = rdState.autoSizeVirtualDisplay,
                    onCheckedChange = { onToggleAutoSizeVirtualDisplay() },
                    colors = SwitchDefaults.colors(checkedThumbColor = ISLAND_ACCENT_TEXT, checkedTrackColor = ISLAND_ACCENT, uncheckedThumbColor = ISLAND_INK_PRIMARY, uncheckedTrackColor = ISLAND_BG, uncheckedBorderColor = ISLAND_BORDER_IDLE)
                )
            }

            Row(
                modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(ISLAND_SURFACE)
                    .border(1.dp, ISLAND_BORDER_IDLE, RoundedCornerShape(12.dp))
                    .clickable { onSetPortraitDeck(!rdState.portraitDeckEnabled); onCollapse() }.padding(horizontal = 10.dp, vertical = 5.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween
            ) {
                Column(modifier = Modifier.weight(1f).padding(end = 8.dp)) {
                    Text("Split Touchpad Deck", color = ISLAND_INK_PRIMARY, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
                    Text(if (rdState.portraitDeckEnabled) "Dedicated bottom trackpad active" else "Off for full edge-to-edge desktop", color = ISLAND_INK_SECONDARY, fontSize = 10.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                Switch(
                    checked = rdState.portraitDeckEnabled,
                    onCheckedChange = { onSetPortraitDeck(it); onCollapse() },
                    colors = SwitchDefaults.colors(checkedThumbColor = ISLAND_ACCENT_TEXT, checkedTrackColor = ISLAND_ACCENT, uncheckedThumbColor = ISLAND_INK_PRIMARY, uncheckedTrackColor = ISLAND_BG, uncheckedBorderColor = ISLAND_BORDER_IDLE)
                )
            }

            IslandSectionTitle("STREAM QUALITY")
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    IslandPill(RdPreset.AUTO.label, rdState.preset == RdPreset.AUTO, Modifier.weight(1f)) { onSelectPreset(RdPreset.AUTO) }
                    IslandPill(RdPreset.ORIGINAL.label, rdState.preset == RdPreset.ORIGINAL, Modifier.weight(1f)) { onSelectPreset(RdPreset.ORIGINAL) }
                }
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    IslandPill("Smooth 60", rdState.preset == RdPreset.SMOOTH, Modifier.weight(1f)) { onSelectPreset(RdPreset.SMOOTH) }
                    IslandPill(RdPreset.ECO.label, rdState.preset == RdPreset.ECO, Modifier.weight(1f)) { onSelectPreset(RdPreset.ECO) }
                }
            }

            IslandSectionTitle("CONTROL & ORIENTATION")
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                IslandPill("Trackpad", rdState.cursorMode == RdCursorMode.TRACKPAD, Modifier.weight(1f)) { onSetCursorMode(RdCursorMode.TRACKPAD) }
                IslandPill("Direct Touch", rdState.cursorMode == RdCursorMode.DIRECT_TOUCH, Modifier.weight(1f)) { onSetCursorMode(RdCursorMode.DIRECT_TOUCH) }
            }
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                RdOrientationPref.entries.forEach { pref ->
                    IslandPill(pref.label, rdState.orientationPref == pref, Modifier.weight(1f)) { onSelectOrientation(pref) }
                }
            }

            if (rdState.monitors.size > 1) {
                IslandSectionTitle("MONITOR")
                Row(modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    rdState.monitors.forEach { mon ->
                        IslandPill("${mon.name} (${mon.width}x${mon.height})", mon.id == rdState.activeMonitor) { onSelectMonitor(mon.id) }
                    }
                }
            }

            IslandSectionTitle("QUICK TOGGLES")
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                IslandPill(if (rdState.audioEnabled) "PC Sound" else "Sound Off", rdState.audioEnabled, Modifier.weight(1f), onClick = onToggleAudio)
                IslandPill("Clip Sync", rdState.clipboardSyncEnabled, Modifier.weight(1f), onClick = onToggleClipboardSync)
                IslandPill("Curtain", rdState.privacyScreenEnabled, Modifier.weight(1f), enabled = rdState.privacyScreenSupported, onClick = onTogglePrivacyScreen)
            }

            IslandSectionTitle("SHORTCUTS")
            Row(modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                IslandPill("Ctrl+Alt+Del", active = false, danger = true) { onSendCtrlAltDel(); onCollapse() }
                IslandPill("Alt+Tab", active = false) { onSendShortcut("tab", false, true, false, false); onCollapse() }
                IslandPill("Win+D", active = false) { onSendShortcut("d", false, false, false, true); onCollapse() }
                IslandPill("Move Win", active = false) { onSendShortcut("right", false, false, true, true); onCollapse() }
                IslandPill("Paste", active = false) { onPasteClipboard(); onCollapse() }
                IslandPill("Gesture Guide", active = false) { onOpenGestureGuide() }
            }

            Column(
                modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(ISLAND_SURFACE)
                    .border(1.dp, ISLAND_BORDER_IDLE, RoundedCornerShape(10.dp))
                    .clickable { telemetryExpanded = !telemetryExpanded }.padding(horizontal = 10.dp, vertical = 8.dp)
            ) {
                Row(modifier = Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween) {
                    Text(telemetryLine, color = ISLAND_INK_SECONDARY, fontFamily = FontFamily.Monospace, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                    Icon(CmdIcons.ChevronDown, "Toggle telemetry details", tint = ISLAND_INK_SECONDARY, modifier = Modifier.size(14.dp))
                }
                AnimatedVisibility(visible = telemetryExpanded) {
                    Column(modifier = Modifier.padding(top = 6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        HorizontalDivider(thickness = 1.dp, color = ISLAND_BORDER_IDLE)
                        Text("Enc/Dec: ${rdState.encMs}/${rdState.decodeMs}ms | Drops: ${rdState.droppedFrames} | Codec: ${rdState.encoderName.ifBlank { "auto" }}", color = ISLAND_INK_PRIMARY, fontFamily = FontFamily.Monospace, fontSize = 10.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
            }

            Box(
                modifier = Modifier.fillMaxWidth().height(44.dp).clip(RoundedCornerShape(12.dp))
                    .background(ISLAND_DANGER_BG).border(1.dp, ISLAND_DANGER_BORDER, RoundedCornerShape(12.dp))
                    .clickable(onClick = onExitRemoteScreen),
                contentAlignment = Alignment.Center
            ) { Text("Exit to Device Hub", color = ISLAND_DANGER_INK, fontSize = 13.sp, fontWeight = FontWeight.SemiBold) }
        }
    }
}

@Composable
internal fun DynamicIslandWindowsPanel(
    activeTab: IslandWindowsTab,
    onTabChange: (IslandWindowsTab) -> Unit,
    savedLaptops: List<SavedLaptop>,
    deviceStatuses: Map<String, DeviceRuntimeStatus>,
    activeConnection: HostConnection?,
    rdHostName: String,
    sessions: List<SessionInfo>,
    loadingSessions: Boolean,
    creatingSession: Boolean,
    onProbeDevices: () -> Unit,
    onSwitchDevice: (SavedLaptop) -> Unit,
    onRefreshTerminals: () -> Unit,
    onOpenTerminalSession: (SessionInfo) -> Unit,
    onQuickLaunchTerminal: (ShellPreset) -> Unit,
    onOpenHub: () -> Unit,
    onOpenTerminal: () -> Unit,
    onCollapse: () -> Unit,
    onRecenter: () -> Unit
) {
    IslandCardShell(maxHeight = 410.dp) {
        Column(modifier = Modifier.fillMaxWidth().padding(12.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth().pointerInput(Unit) { detectTapGestures(onDoubleTap = { onRecenter() }) },
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp)
            ) {
                Row(
                    modifier = Modifier.weight(1f).clip(RoundedCornerShape(12.dp)).background(ISLAND_SURFACE)
                        .border(1.dp, ISLAND_BORDER_IDLE, RoundedCornerShape(12.dp)).padding(3.dp),
                    horizontalArrangement = Arrangement.spacedBy(3.dp)
                ) {
                    IslandSegmentTab("Devices", activeTab == IslandWindowsTab.DEVICES, Modifier.weight(1f)) { onTabChange(IslandWindowsTab.DEVICES) }
                    IslandSegmentTab("Terminal", activeTab == IslandWindowsTab.TERMINAL, Modifier.weight(1f)) { onTabChange(IslandWindowsTab.TERMINAL) }
                }
                IslandIconAction(CmdIcons.Refresh, "Refresh list") {
                    if (activeTab == IslandWindowsTab.DEVICES) onProbeDevices() else onRefreshTerminals()
                }
                IslandIconAction(IslandChevronUpVec, "Collapse panel", onCollapse)
            }

            if (activeTab == IslandWindowsTab.DEVICES) {
                Column(modifier = Modifier.fillMaxWidth().weight(1f, fill = false).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (savedLaptops.isEmpty()) {
                        Column(
                            modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(ISLAND_SURFACE).padding(14.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(8.dp)
                        ) {
                            Text("No saved PCs yet", color = ISLAND_INK_PRIMARY, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                            IslandPill("Open Device Hub", active = true) { onCollapse(); onOpenHub() }
                        }
                    } else {
                        savedLaptops.forEach { laptop ->
                            val st = deviceStatuses[laptop.id]
                            val isCurrent = isMatchingLaptop(laptop, activeConnection, rdHostName)
                            val dot = when {
                                st?.status?.isOnline == true -> ISLAND_LIVE
                                st?.status == ProbeStatus.CHECKING -> Color(0xFF60A5FA)
                                isCurrent -> ISLAND_LIVE
                                else -> Color(0xFF64748B)
                            }
                            val sub = buildString {
                                append(st?.routeLabel?.takeIf { it.isNotBlank() } ?: if (isCurrent) "Connected" else "Saved PC")
                                if (st != null && st.latencyMs > 0) append(" - ${st.latencyMs}ms")
                            }
                            Row(
                                modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp))
                                    .background(if (isCurrent) Color(0xFF10203A) else ISLAND_SURFACE)
                                    .border(1.dp, if (isCurrent) ISLAND_ACCENT else ISLAND_BORDER_IDLE, RoundedCornerShape(12.dp))
                                    .clickable { onCollapse(); if (!isCurrent) onSwitchDevice(laptop) }
                                    .padding(horizontal = 12.dp, vertical = 10.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(10.dp)
                            ) {
                                Box(modifier = Modifier.size(8.dp).clip(CircleShape).background(dot))
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(laptop.displayName, color = ISLAND_INK_PRIMARY, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    Text(sub, color = ISLAND_INK_SECONDARY, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                }
                                Text(if (isCurrent) "Active" else "Switch", color = if (isCurrent) ISLAND_LIVE else ISLAND_INK_PRIMARY, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
                            }
                        }
                    }
                }
            } else {
                Column(modifier = Modifier.fillMaxWidth().weight(1f, fill = false).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (loadingSessions && sessions.isEmpty()) {
                        Row(modifier = Modifier.fillMaxWidth().padding(14.dp), horizontalArrangement = Arrangement.Center, verticalAlignment = Alignment.CenterVertically) {
                            CircularProgressIndicator(color = ISLAND_ACCENT, strokeWidth = 2.dp, modifier = Modifier.size(18.dp))
                            Spacer(Modifier.width(8.dp))
                            Text("Loading terminals...", color = ISLAND_INK_SECONDARY, fontSize = 12.sp)
                        }
                    } else if (sessions.isEmpty()) {
                        Box(modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(ISLAND_SURFACE).padding(14.dp), contentAlignment = Alignment.Center) {
                            Text("No active terminals on this PC", color = ISLAND_INK_SECONDARY, fontSize = 12.sp)
                        }
                    } else {
                        sessions.forEach { session ->
                            val title = session.title.ifBlank { session.shell.ifBlank { "Terminal" } }
                            val badge = session.shell.ifBlank { session.hostBadge }
                            val pidTag = if (session.pid > 0) "PID ${session.pid}" else session.hostBadge
                            val preview = session.preview.lineSequence().lastOrNull { it.isNotBlank() }?.trim() ?: session.processes.lastOrNull() ?: "Ready"
                            Column(
                                modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(ISLAND_SURFACE)
                                    .border(1.dp, ISLAND_BORDER_IDLE, RoundedCornerShape(12.dp))
                                    .clickable { onCollapse(); onOpenTerminalSession(session) }
                                    .padding(horizontal = 11.dp, vertical = 9.dp),
                                verticalArrangement = Arrangement.spacedBy(3.dp)
                            ) {
                                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
                                    Box(modifier = Modifier.size(7.dp).clip(CircleShape).background(if (session.alive) ISLAND_LIVE else Color(0xFF64748B)))
                                    Text(title, color = ISLAND_INK_PRIMARY, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                                    Text("$badge | $pidTag", color = ISLAND_INK_SECONDARY, fontFamily = FontFamily.Monospace, fontSize = 10.sp, maxLines = 1)
                                }
                                Text(preview, color = ISLAND_INK_SECONDARY, fontFamily = FontFamily.Monospace, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                        }
                    }
                }
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    IslandPill(if (creatingSession) "Launching..." else "+ PowerShell", active = true, Modifier.weight(1.1f), enabled = !creatingSession) {
                        onCollapse(); onQuickLaunchTerminal(ShellPreset.POWERSHELL)
                    }
                    IslandPill("+ CMD", active = false, Modifier.weight(0.85f), enabled = !creatingSession) {
                        onCollapse(); onQuickLaunchTerminal(ShellPreset.CMD)
                    }
                    IslandPill("All Terminals", active = false, Modifier.weight(1.15f)) {
                        onCollapse(); onOpenTerminal()
                    }
                }
            }
        }
    }
}

@Composable
private fun IslandCardShell(maxHeight: Dp, content: @Composable () -> Unit) {
    val shape = RoundedCornerShape(24.dp)
    Box(
        modifier = Modifier.widthIn(max = 356.dp).fillMaxWidth().heightIn(max = maxHeight)
            .shadow(14.dp, shape, clip = false, ambientColor = Color.Black, spotColor = Color.Black)
            .clip(shape).background(ISLAND_BG).border(0.75.dp, ISLAND_SPECULAR_BORDER, shape).pointerInput(Unit) {}
    ) { content() }
}

@Composable
private fun IslandSectionTitle(text: String) {
    Text(text, color = ISLAND_INK_SECONDARY, fontSize = 10.sp, fontWeight = FontWeight.SemiBold, letterSpacing = 0.6.sp)
}

@Composable
private fun IslandPill(label: String, active: Boolean, modifier: Modifier = Modifier, danger: Boolean = false, enabled: Boolean = true, onClick: () -> Unit) {
    val bg = when { danger -> ISLAND_DANGER_BG; active -> ISLAND_ACCENT; else -> ISLAND_SURFACE_ALT }
    val border = when { danger -> ISLAND_DANGER_BORDER; active -> ISLAND_ACCENT; else -> ISLAND_BORDER_IDLE }
    val fg = when { !enabled -> ISLAND_INK_SECONDARY; danger -> ISLAND_DANGER_INK; active -> ISLAND_ACCENT_TEXT; else -> ISLAND_INK_PRIMARY }
    Box(
        modifier = modifier.height(40.dp).clip(RoundedCornerShape(10.dp)).background(bg)
            .border(1.dp, border, RoundedCornerShape(10.dp)).clickable(enabled = enabled, onClick = onClick).padding(horizontal = 10.dp),
        contentAlignment = Alignment.Center
    ) { Text(label, color = fg, fontSize = 11.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis) }
}

@Composable
private fun IslandSegmentTab(label: String, selected: Boolean, modifier: Modifier, onClick: () -> Unit) {
    Box(
        modifier = modifier.height(36.dp).clip(RoundedCornerShape(9.dp))
            .background(if (selected) ISLAND_ACCENT else Color.Transparent).clickable(onClick = onClick),
        contentAlignment = Alignment.Center
    ) { Text(label, color = if (selected) ISLAND_ACCENT_TEXT else ISLAND_INK_SECONDARY, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1) }
}

@Composable
private fun IslandIconAction(icon: ImageVector, desc: String, onClick: () -> Unit) {
    Box(
        modifier = Modifier.size(40.dp).clip(RoundedCornerShape(11.dp)).background(ISLAND_SURFACE_ALT)
            .border(1.dp, ISLAND_BORDER_IDLE, RoundedCornerShape(11.dp)).clickable(onClick = onClick),
        contentAlignment = Alignment.Center
    ) { Icon(icon, desc, tint = ISLAND_INK_PRIMARY, modifier = Modifier.size(16.dp)) }
}

private fun formatPathLabel(raw: String): String = when (raw.lowercase()) {
    "iroh" -> "Iroh P2P"
    "lan" -> "Direct LAN"
    "direct" -> "Direct P2P"
    "relay" -> "Relay"
    "tailscale" -> "Tailscale"
    else -> raw.ifBlank { "Auto" }
}

private fun isMatchingLaptop(laptop: SavedLaptop, conn: HostConnection?, rdHostName: String): Boolean {
    if (conn != null) {
        if (conn.irohNodeId.isNotBlank() && conn.irohNodeId == laptop.irohNodeId) return true
        val h = conn.host
        if (h.isNotBlank() && (h == laptop.lanIp || h == laptop.tailscaleIp || h == laptop.lastHost)) return true
    }
    return rdHostName.isNotBlank() && rdHostName.equals(laptop.displayName, ignoreCase = true)
}

private val IslandChevronUpVec by lazy {
    ImageVector.Builder("IslandChevronUp", 20.dp, 20.dp, 24f, 24f).apply {
        path(stroke = SolidColor(Color.Black), strokeLineWidth = 2f, strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round) {
            moveTo(6f, 15f); lineTo(12f, 9f); lineTo(18f, 15f)
        }
    }.build()
}
