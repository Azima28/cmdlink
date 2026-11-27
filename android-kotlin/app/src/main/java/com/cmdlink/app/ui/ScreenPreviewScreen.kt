package com.cmdlink.app.ui

import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.viewmodel.compose.LocalViewModelStoreOwner
import androidx.lifecycle.viewmodel.compose.viewModel
import com.cmdlink.app.data.SavedLaptop
import com.cmdlink.app.rd.RdOrientationPref
import com.cmdlink.app.rd.RdPreset
import com.cmdlink.app.rd.RdScaleMode
import com.cmdlink.app.rd.RdUiState

private val BEZEL_BG = Color(0xFF0A0F18)
private val BEZEL_BORDER = Color(0xFF1F2A3C)
private val GLASS_BG = Color(0xD40B1018)
private val GLASS_BORDER = Color(0x40FFFFFF)
private val GLASS_INK = Color(0xFFF8FAFC)
private val GLASS_MUTED = Color(0xFFCBD5E1)

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ScreenPreviewScreen(
    state: AppUiState,
    rdState: RdUiState,
    onBackToHub: () -> Unit,
    onRefreshPreview: () -> Unit,
    onEnterRemoteControl: () -> Unit,
    onSelectScaleMode: (RdScaleMode) -> Unit,
    onSelectPreset: (RdPreset) -> Unit,
    onSelectOrientation: (RdOrientationPref) -> Unit,
    onSelectMonitor: (Int) -> Unit,
    onToggleAudio: () -> Unit,
    onToggleClipboardSync: () -> Unit,
    onSwitchLaptop: (SavedLaptop) -> Unit,
    onAddLaptop: () -> Unit,
    onToggleTheme: () -> Unit,
    onDisconnect: () -> Unit,
    onSetAutoSizeVirtualDisplay: ((Boolean) -> Unit)? = null,
    onSwitchWindowsUser: (() -> Unit)? = null,
    modifier: Modifier = Modifier
) {
    val wb = LocalWorkbench.current
    val preview = state.screenPreview
    val vmOwner = LocalViewModelStoreOwner.current
    val setAutoSize: (Boolean) -> Unit = onSetAutoSizeVirtualDisplay ?: if (vmOwner != null) {
        val vm: CmdLinkViewModel = viewModel(viewModelStoreOwner = vmOwner)
        vm.rdCtrl::setAutoSizeVirtualDisplay
    } else {
        {}
    }
    val qualityOptions = buildList {
        add(RdPreset.AUTO to "Auto Smart")
        add(RdPreset.ORIGINAL to "Original Max")
        if (rdState.preset == RdPreset.CRISP) add(RdPreset.CRISP to "Crisp 1440p")
        add(RdPreset.SMOOTH to "Smooth 60")
        add(RdPreset.ECO to "Low Data")
    }

    Column(
        modifier = modifier
            .fillMaxSize().background(wb.canvas).statusBarsPadding()
            .windowInsetsPadding(WindowInsets.navigationBars.only(WindowInsetsSides.Horizontal))
    ) {
        WorkspaceTopBar(
            state = state, onBack = onBackToHub, onSwitchLaptop = onSwitchLaptop,
            onAddLaptop = onAddLaptop, onToggleTheme = onToggleTheme, onDisconnect = onDisconnect,
            onRefresh = onRefreshPreview, showDisconnectIcon = true, onSwitchWindowsUser = onSwitchWindowsUser
        )

        Column(
            modifier = Modifier.fillMaxWidth().weight(1f).verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp, vertical = 14.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp)
        ) {
            HeroLiveMonitorCard(preview, rdState, onRefreshPreview, onSelectMonitor, onEnterRemoteControl)

            val userBadge = formatWindowsSessionBadge(state.activeHostStatus)
            if (userBadge.isNotBlank() && onSwitchWindowsUser != null) {
                Row(
                    modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(wb.surface)
                        .border(1.dp, wb.border, RoundedCornerShape(14.dp)).clickable(onClick = onSwitchWindowsUser)
                        .padding(horizontal = 14.dp, vertical = 11.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween
                ) {
                    Column(Modifier.weight(1f)) {
                        Text("Windows User Session", color = wb.inkSecondary, fontSize = 11.sp, fontWeight = FontWeight.Medium)
                        Text(userBadge, color = wb.inkPrimary, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    Text("Switch", color = wb.accentText, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
                }
            }

            Column(
                modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(18.dp))
                    .background(wb.surface).border(1.dp, wb.border, RoundedCornerShape(18.dp)).padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp)
            ) {
                PreviewConfigSection("Display Mode") {
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        RdScaleMode.entries.forEach { mode ->
                            PreviewChip(mode.label, rdState.scaleMode == mode) { onSelectScaleMode(mode) }
                        }
                    }
                }
                PhoneAutoSizeCard(
                    rdState = rdState,
                    onSetAutoSize = setAutoSize
                )
                PreviewConfigSection("Stream Quality") {
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        qualityOptions.forEach { (preset, label) ->
                            PreviewChip(label, rdState.preset == preset) { onSelectPreset(preset) }
                        }
                    }
                }
                PreviewConfigSection("Orientation") {
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        RdOrientationPref.entries.forEach { pref ->
                            PreviewChip(pref.label, rdState.orientationPref == pref, Modifier.weight(1f)) { onSelectOrientation(pref) }
                        }
                    }
                }
                HorizontalDivider(thickness = 0.5.dp, color = wb.border)
                PreviewToggleRow(
                    icon = if (rdState.audioEnabled) CmdIcons.VolumeOn else CmdIcons.VolumeOff,
                    title = "PC Sound",
                    subtitle = if (rdState.audioEnabled) "Low-latency stereo audio on" else "Audio muted",
                    checked = rdState.audioEnabled,
                    onToggle = onToggleAudio
                )
                HorizontalDivider(thickness = 0.5.dp, color = wb.border)
                PreviewToggleRow(
                    icon = CmdIcons.Clipboard,
                    title = "2-Way Clipboard",
                    subtitle = if (rdState.clipboardSyncEnabled) "Syncs text between PC and phone" else "Clipboard sync paused",
                    checked = rdState.clipboardSyncEnabled,
                    onToggle = onToggleClipboardSync
                )
            }
        }

        Box(Modifier.fillMaxWidth().background(wb.canvas).padding(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 12.dp)) {
            Button(
                onClick = onEnterRemoteControl, shape = RoundedCornerShape(15.dp),
                colors = ButtonDefaults.buttonColors(containerColor = wb.accent, contentColor = wb.onAccent),
                modifier = Modifier.fillMaxWidth().height(54.dp)
            ) {
                Icon(CmdIcons.Monitor, null, modifier = Modifier.size(19.dp))
                Spacer(Modifier.width(8.dp))
                Text("Start Remote Control", fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
            }
        }
    }
}

@Composable
private fun HeroLiveMonitorCard(
    preview: ScreenPreviewState,
    rdState: RdUiState,
    onRefreshPreview: () -> Unit,
    onSelectMonitor: (Int) -> Unit,
    onEnterRemoteControl: () -> Unit
) {
    val wb = LocalWorkbench.current
    val pulse by rememberInfiniteTransition(label = "preview_pulse").animateFloat(
        initialValue = 0.52f, targetValue = 1f,
        animationSpec = infiniteRepeatable(tween(900), RepeatMode.Reverse), label = "pulse_alpha"
    )
    val resW = if (preview.nativeWidth > 0) preview.nativeWidth else rdState.videoWidth
    val resH = if (preview.nativeHeight > 0) preview.nativeHeight else rdState.videoHeight
    val displayLabel = if (resW > 0 && resH > 0) "Display ${rdState.activeMonitor + 1} - ${resW}x${resH}" else "Display ${rdState.activeMonitor + 1}"
    val (statusDot, statusText) = when {
        preview.hostState == "uac_or_locked" -> Color(0xFFF59E0B) to "Locked / UAC"
        preview.hostState == "no_display" -> Color(0xFFEF4444) to "No Display"
        preview.loading -> Color(0xFF60A5FA) to "Refreshing..."
        preview.error != null && preview.bitmap == null -> Color(0xFFEF4444) to "Unavailable"
        else -> Color(0xFF22C55E) to "Live Preview"
    }
    val totalMonitors = maxOf(rdState.monitors.size, preview.monitorCount)

    Column(
        modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(20.dp)).background(wb.surface)
            .border(1.dp, wb.border, RoundedCornerShape(20.dp)).padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp)
    ) {
        Box(
            modifier = Modifier.fillMaxWidth().aspectRatio(16f / 9f).clip(RoundedCornerShape(14.dp))
                .background(BEZEL_BG).border(1.5.dp, BEZEL_BORDER, RoundedCornerShape(14.dp))
                .clickable(onClick = onEnterRemoteControl)
        ) {
            when {
                preview.hostState == "uac_or_locked" || preview.hostState == "no_display" -> {
                    val isLocked = preview.hostState == "uac_or_locked"
                    PreviewNoticeOverlay(
                        icon = if (isLocked) CmdIcons.Shield else CmdIcons.Monitor,
                        iconTint = if (isLocked) Color(0xFFFBBF24) else GLASS_MUTED,
                        title = if (isLocked) "Protected Windows Screen" else "No Active Display",
                        body = preview.hostDetail.ifBlank {
                            if (isLocked) "Unlock Windows or respond to the UAC prompt on your PC."
                            else "No active monitor detected on host."
                        },
                        actionLabel = "Refresh",
                        onAction = onRefreshPreview
                    )
                }
                preview.bitmap != null -> {
                    Image(preview.bitmap, "Live Windows desktop preview", contentScale = ContentScale.Fit, modifier = Modifier.fillMaxSize())
                    Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(Color(0x3305080E), Color.Transparent, Color(0x5505080E)))))
                    Row(
                        modifier = Modifier.align(Alignment.Center).clip(RoundedCornerShape(22.dp))
                            .background(GLASS_BG).border(1.dp, GLASS_BORDER, RoundedCornerShape(22.dp))
                            .padding(horizontal = 14.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)
                    ) {
                        PlayTriangleGlyph(GLASS_INK)
                        Text("Tap to Control", color = GLASS_INK, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
                    }
                }
                preview.loading -> {
                    Column(
                        modifier = Modifier.align(Alignment.Center).alpha(pulse).padding(16.dp),
                        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(10.dp)
                    ) {
                        CircularProgressIndicator(strokeWidth = 2.5.dp, color = Color(0xFF60A5FA), modifier = Modifier.size(26.dp))
                        Text("Loading desktop preview...", color = GLASS_INK, fontSize = 12.sp, fontWeight = FontWeight.Medium)
                    }
                }
                else -> PreviewNoticeOverlay(
                    icon = CmdIcons.Monitor, iconTint = GLASS_MUTED, title = "Preview Unavailable",
                    body = preview.error ?: "Tap Retry to capture a live snapshot, or start Remote Control.",
                    actionLabel = "Retry", onAction = onRefreshPreview
                )
            }

            Box(
                modifier = Modifier.align(Alignment.TopStart).padding(10.dp).clip(RoundedCornerShape(9.dp))
                    .background(GLASS_BG).border(0.75.dp, GLASS_BORDER, RoundedCornerShape(9.dp))
                    .padding(horizontal = 9.dp, vertical = 5.dp)
            ) {
                Text(displayLabel, color = GLASS_INK, fontFamily = FontFamily.Monospace, fontSize = 11.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
            }
            Row(
                modifier = Modifier.align(Alignment.TopEnd).padding(10.dp).clip(RoundedCornerShape(9.dp))
                    .background(GLASS_BG).border(0.75.dp, GLASS_BORDER, RoundedCornerShape(9.dp))
                    .padding(horizontal = 9.dp, vertical = 5.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)
            ) {
                Box(Modifier.size(7.dp).clip(CircleShape).background(statusDot))
                Text(statusText, color = GLASS_INK, fontSize = 11.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
            }
        }

        if (totalMonitors > 1) {
            LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                val ids = if (rdState.monitors.size > 1) rdState.monitors.map { it.id to "${it.name} (${it.width}x${it.height})" }
                else List(totalMonitors) { idx -> idx to "Display ${idx + 1}" }
                items(ids, key = { it.first }) { (monId, label) ->
                    PreviewChip(label, rdState.activeMonitor == monId) { onSelectMonitor(monId) }
                }
            }
        }
    }
}

@Composable
private fun PreviewNoticeOverlay(icon: ImageVector, iconTint: Color, title: String, body: String, actionLabel: String, onAction: () -> Unit) {
    Box(Modifier.fillMaxSize().padding(16.dp), contentAlignment = Alignment.Center) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Icon(icon, null, tint = iconTint, modifier = Modifier.size(24.dp))
            Text(title, color = GLASS_INK, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
            Text(body, color = GLASS_MUTED, fontSize = 11.sp, textAlign = TextAlign.Center, maxLines = 2, overflow = TextOverflow.Ellipsis)
            OutlinedButton(
                onClick = onAction, border = BorderStroke(1.dp, GLASS_BORDER), shape = RoundedCornerShape(10.dp),
                contentPadding = PaddingValues(horizontal = 16.dp), modifier = Modifier.padding(top = 2.dp).height(40.dp)
            ) { Text(actionLabel, color = GLASS_INK, fontSize = 12.sp, fontWeight = FontWeight.SemiBold) }
        }
    }
}

@Composable
private fun PlayTriangleGlyph(tint: Color) {
    Canvas(Modifier.size(12.dp)) {
        val p = Path().apply {
            moveTo(size.width * 0.18f, size.height * 0.1f); lineTo(size.width * 0.92f, size.height * 0.5f)
            lineTo(size.width * 0.18f, size.height * 0.9f); close()
        }
        drawPath(p, color = tint)
    }
}

@Composable
private fun PreviewConfigSection(title: String, content: @Composable () -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(title, color = LocalWorkbench.current.inkSecondary, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
        content()
    }
}

@Composable
private fun PreviewChip(label: String, selected: Boolean, modifier: Modifier = Modifier, onClick: () -> Unit) {
    val wb = LocalWorkbench.current
    Box(
        modifier = modifier.heightIn(min = 40.dp).clip(RoundedCornerShape(11.dp))
            .background(if (selected) wb.accent else wb.surfaceAlt)
            .border(1.dp, if (selected) wb.accent else wb.borderInteractive, RoundedCornerShape(11.dp))
            .clickable(onClick = onClick).padding(horizontal = 13.dp, vertical = 8.dp),
        contentAlignment = Alignment.Center
    ) {
        Text(label, color = if (selected) wb.onAccent else wb.inkPrimary, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun PreviewToggleRow(icon: ImageVector, title: String, subtitle: String, checked: Boolean, onToggle: () -> Unit) {
    val wb = LocalWorkbench.current
    Row(
        modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).clickable(onClick = onToggle),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        Box(
            modifier = Modifier.size(36.dp).clip(RoundedCornerShape(10.dp)).background(if (checked) wb.accentMuted else wb.surfaceAlt),
            contentAlignment = Alignment.Center
        ) { Icon(icon, null, tint = if (checked) wb.accentText else wb.inkSecondary, modifier = Modifier.size(18.dp)) }
        Column(Modifier.weight(1f)) {
            Text(title, color = wb.inkPrimary, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(subtitle, color = wb.inkSecondary, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Switch(
            checked = checked, onCheckedChange = { onToggle() },
            colors = SwitchDefaults.colors(
                checkedThumbColor = wb.onAccent, checkedTrackColor = wb.accent,
                uncheckedThumbColor = wb.inkSecondary, uncheckedTrackColor = wb.surfaceAlt, uncheckedBorderColor = wb.borderInteractive
            )
        )
    }
}

@Composable
private fun PhoneAutoSizeCard(rdState: RdUiState, onSetAutoSize: (Boolean) -> Unit) {
    val wb = LocalWorkbench.current
    val vw = if (rdState.virtualDisplayWidth > 0) rdState.virtualDisplayWidth else rdState.videoWidth
    val vh = if (rdState.virtualDisplayHeight > 0) rdState.virtualDisplayHeight else rdState.videoHeight
    val statusText = when {
        rdState.virtualDisplayActive && vw > 0 && vh > 0 -> "Virtual Active (${vw}x${vh})"
        rdState.virtualDisplayActive -> "Virtual Active"
        rdState.connected && !rdState.virtualDisplaySupported ->
            rdState.virtualDisplayHint.ifBlank { "Setup in CmdLink PC -> Security" }
        !rdState.virtualDisplaySupported && rdState.virtualDisplayHint.isNotBlank() ->
            rdState.virtualDisplayHint
        rdState.autoSizeVirtualDisplay ->
            rdState.virtualDisplayHint.ifBlank { "Ready - matches PC display to phone size" }
        else -> "Ready (Off) - using physical PC monitor"
    }
    val active = rdState.virtualDisplayActive
    val cardBg = if (active) wb.live.copy(alpha = 0.08f) else wb.surfaceAlt
    val borderColor = if (active) wb.live.copy(alpha = 0.55f) else wb.borderInteractive
    val iconBg = when {
        active -> wb.live.copy(alpha = 0.16f)
        rdState.autoSizeVirtualDisplay -> wb.accentMuted
        else -> wb.surface
    }
    val iconTint = when {
        active -> wb.liveText
        rdState.autoSizeVirtualDisplay -> wb.accentText
        else -> wb.inkSecondary
    }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(13.dp))
            .background(cardBg)
            .border(1.dp, borderColor, RoundedCornerShape(13.dp))
            .clickable { onSetAutoSize(!rdState.autoSizeVirtualDisplay) }
            .padding(horizontal = 12.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        Box(
            modifier = Modifier.size(36.dp).clip(RoundedCornerShape(10.dp)).background(iconBg),
            contentAlignment = Alignment.Center
        ) { Icon(CmdIcons.FitScale, null, tint = iconTint, modifier = Modifier.size(18.dp)) }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                text = "Phone Auto-Size (Virtual Display)",
                color = wb.inkPrimary, fontSize = 13.sp, fontWeight = FontWeight.SemiBold,
                maxLines = 1, overflow = TextOverflow.Ellipsis
            )
            Text(
                text = statusText,
                color = if (active) wb.liveText else wb.inkSecondary,
                fontSize = 11.sp, lineHeight = 14.sp, maxLines = 2, overflow = TextOverflow.Ellipsis
            )
        }
        Switch(
            checked = rdState.autoSizeVirtualDisplay,
            onCheckedChange = onSetAutoSize,
            colors = SwitchDefaults.colors(
                checkedThumbColor = wb.onAccent, checkedTrackColor = wb.accent,
                uncheckedThumbColor = wb.inkSecondary, uncheckedTrackColor = wb.surface, uncheckedBorderColor = wb.borderInteractive
            )
        )
    }
}

