package com.cmdlink.app.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.background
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
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.util.lerp
import com.cmdlink.app.data.SavedLaptop
import com.cmdlink.app.data.ShellPreset
import com.cmdlink.app.data.TransferUiState
import com.cmdlink.app.rd.RdOrientationPref
import com.cmdlink.app.rd.RdPreset
import com.cmdlink.app.rd.RdUiState
import kotlinx.coroutines.launch
import kotlin.math.absoluteValue

@Composable
fun DeviceHubScreen(
    state: AppUiState,
    rdState: RdUiState,
    transferState: TransferUiState,
    activeShellCount: Int,
    onBack: () -> Unit,
    onSwitchLaptop: (SavedLaptop) -> Unit,
    onAddLaptop: () -> Unit,
    onToggleTheme: () -> Unit,
    onDisconnect: () -> Unit,
    onSelectPreset: (RdPreset) -> Unit,
    onSelectOrientation: (RdOrientationPref) -> Unit,
    onOpenRemoteDesktop: () -> Unit,
    onOpenTerminal: () -> Unit,
    onOpenTerminalWindows: () -> Unit,
    onQuickLaunchShell: (ShellPreset) -> Unit,
    onOpenFiles: () -> Unit,
    onOpenFolderShortcut: (String) -> Unit,
    onSelectPreferredMode: (AppScreen) -> Unit,
    onToggleAutoEnter: (Boolean) -> Unit,
    onToggleTransferTray: () -> Unit,
    onCancelTransfer: (String) -> Unit,
    onRetryTransfer: (String) -> Unit,
    onDismissTransfer: (String) -> Unit,
    onClearTransfers: () -> Unit,
    onSwitchWindowsUser: (() -> Unit)? = null,
    modifier: Modifier = Modifier
) {
    val wb = LocalWorkbench.current
    val scope = rememberCoroutineScope()
    val initialPage = when (state.preferredLandingTab) { AppScreen.TERMINAL -> 1; AppScreen.FILES -> 2; else -> 0 }
    val pagerState = rememberPagerState(initialPage = initialPage) { 3 }
    val segments = listOf("Remote Desktop", "Terminal", "Files")
    val pageToScreen = listOf(AppScreen.SCREEN_PREVIEW, AppScreen.TERMINAL, AppScreen.FILES)

    LaunchedEffect(pagerState) {
        snapshotFlow { pagerState.settledPage }.collect { settled -> onSelectPreferredMode(pageToScreen[settled.coerceIn(0, 2)]) }
    }

    Column(
        modifier = modifier.fillMaxSize().background(wb.canvas).statusBarsPadding()
            .windowInsetsPadding(WindowInsets.navigationBars.only(WindowInsetsSides.Horizontal))
    ) {
        WorkspaceTopBar(state, onBack, onSwitchLaptop, onAddLaptop, onToggleTheme, onDisconnect, showDisconnectIcon = true, onSwitchWindowsUser = onSwitchWindowsUser)
        Spacer(Modifier.height(12.dp))

        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp).clip(RoundedCornerShape(14.dp)).background(wb.surfaceAlt).padding(4.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp)
        ) {
            segments.forEachIndexed { idx, label ->
                val selected = pagerState.currentPage == idx
                Box(
                    modifier = Modifier.weight(1f).height(40.dp).clip(RoundedCornerShape(10.dp))
                        .background(if (selected) wb.surface else Color.Transparent)
                        .clickable { scope.launch { pagerState.animateScrollToPage(idx) } }.padding(horizontal = 6.dp),
                    contentAlignment = Alignment.Center
                ) {
                    Text(label, color = if (selected) wb.accentText else wb.inkSecondary, fontSize = 12.sp, fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }

        Spacer(Modifier.height(14.dp))

        HorizontalPager(
            state = pagerState,
            contentPadding = PaddingValues(horizontal = 24.dp),
            pageSpacing = 12.dp,
            modifier = Modifier.fillMaxWidth().weight(1f)
        ) { page ->
            val pageOffset = ((pagerState.currentPage - page) + pagerState.currentPageOffsetFraction).absoluteValue.coerceIn(0f, 1f)
            val scale = lerp(1f, 0.94f, pageOffset)
            val alpha = lerp(1f, 0.62f, pageOffset)
            Box(
                modifier = Modifier.fillMaxSize()
                    .graphicsLayer { scaleX = scale; scaleY = scale; this.alpha = alpha }
                    .clip(RoundedCornerShape(22.dp)).background(wb.surface).padding(18.dp)
            ) {
                when (page) {
                    0 -> RemoteDesktopHubSlide(state, rdState, onSelectPreset, onSelectOrientation, onOpenRemoteDesktop)
                    1 -> TerminalHubSlide(state, activeShellCount, onQuickLaunchShell, onOpenTerminalWindows, onOpenTerminal)
                    else -> FilesHubSlide(state, transferState, onOpenFolderShortcut, onOpenFiles)
                }
            }
        }

        Spacer(Modifier.height(12.dp))
        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Center, verticalAlignment = Alignment.CenterVertically) {
            repeat(3) { idx ->
                val active = pagerState.currentPage == idx
                val dotW by animateDpAsState(if (active) 22.dp else 7.dp, label = "dotW")
                val dotColor by animateColorAsState(if (active) wb.accent else wb.borderInteractive, label = "dotColor")
                Box(
                    modifier = Modifier.padding(horizontal = 3.dp).width(dotW).height(7.dp).clip(CircleShape)
                        .background(dotColor).clickable { scope.launch { pagerState.animateScrollToPage(idx) } }
                )
            }
        }

        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 10.dp)
                .clip(RoundedCornerShape(14.dp)).background(wb.surface)
                .clickable { onSelectPreferredMode(pageToScreen[pagerState.currentPage]); onToggleAutoEnter(!state.autoEnterPreferredMode) }
                .padding(horizontal = 16.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text("Remember my choice", color = wb.inkPrimary, fontSize = 13.sp, fontWeight = FontWeight.Medium)
                Text(
                    text = if (state.autoEnterPreferredMode) "Opens ${segments[pagerState.currentPage]} directly next time" else "Always open Device Hub on connect",
                    color = wb.inkSecondary, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis
                )
            }
            Switch(
                checked = state.autoEnterPreferredMode,
                onCheckedChange = { checked -> onSelectPreferredMode(pageToScreen[pagerState.currentPage]); onToggleAutoEnter(checked) },
                colors = SwitchDefaults.colors(
                    checkedThumbColor = wb.onAccent, checkedTrackColor = wb.accent,
                    uncheckedThumbColor = wb.inkSecondary, uncheckedTrackColor = wb.surfaceAlt, uncheckedBorderColor = wb.borderInteractive
                )
            )
        }

        FileTransferTray(transferState, onToggleTransferTray, onCancelTransfer, onRetryTransfer, onDismissTransfer, onClearTransfers)
    }
}

@Composable
private fun RemoteDesktopHubSlide(
    state: AppUiState,
    rdState: RdUiState,
    onSelectPreset: (RdPreset) -> Unit,
    onSelectOrientation: (RdOrientationPref) -> Unit,
    onOpenRemoteDesktop: () -> Unit
) {
    val wb = LocalWorkbench.current
    val resText = if (rdState.videoWidth > 0 && rdState.videoHeight > 0) "${rdState.videoWidth}x${rdState.videoHeight}" else "${rdState.preset.maxH}p ${rdState.preset.maxFps}fps"
    val monitorBadge = if (rdState.monitors.size > 1) "${rdState.monitors.size} Displays - $resText" else resText

    Column(modifier = Modifier.fillMaxSize(), verticalArrangement = Arrangement.SpaceBetween) {
        Column(modifier = Modifier.weight(1f).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Box(
                modifier = Modifier.fillMaxWidth().aspectRatio(16f / 9f).clip(RoundedCornerShape(14.dp))
                    .background(Brush.linearGradient(listOf(Color(0xFF0B1220), Color(0xFF152238), Color(0xFF0E1729)))).padding(12.dp)
            ) {
                Column(modifier = Modifier.align(Alignment.Center).fillMaxWidth(0.76f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Box(modifier = Modifier.fillMaxWidth().height(54.dp).clip(RoundedCornerShape(8.dp)).background(Color(0x33FFFFFF)).padding(8.dp)) {
                        Row(horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                            Box(Modifier.size(6.dp).clip(CircleShape).background(Color(0xFF60A5FA)))
                            Box(Modifier.size(6.dp).clip(CircleShape).background(Color(0xFF4ADE80)))
                            Box(Modifier.size(6.dp).clip(CircleShape).background(Color(0xFF94A3B8)))
                        }
                        Box(modifier = Modifier.align(Alignment.BottomStart).fillMaxWidth(0.62f).height(6.dp).clip(RoundedCornerShape(3.dp)).background(Color(0x40FFFFFF)))
                    }
                    Box(modifier = Modifier.fillMaxWidth().height(10.dp).clip(RoundedCornerShape(5.dp)).background(Color(0x282563EB)))
                }
                Row(
                    modifier = Modifier.align(Alignment.TopStart).clip(RoundedCornerShape(8.dp)).background(Color(0xAA070A0F)).padding(horizontal = 9.dp, vertical = 5.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)
                ) {
                    Box(Modifier.size(7.dp).clip(CircleShape).background(if (rdState.connected) wb.live else wb.info))
                    Text(monitorBadge, color = Color(0xFFF1F5F9), fontFamily = FontFamily.Monospace, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
                }
                Text(
                    text = if (rdState.connected && rdState.isPaused) "Paused" else state.hostName.ifBlank { "Windows PC" },
                    color = Color(0xFF94A3B8), fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.align(Alignment.BottomStart)
                )
            }
            LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                items(RdPreset.entries) { preset -> HubQuickChip(preset.label, rdState.preset == preset) { onSelectPreset(preset) } }
            }
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                RdOrientationPref.entries.forEach { pref ->
                    HubQuickChip(pref.label, rdState.orientationPref == pref, Modifier.weight(1f)) { onSelectOrientation(pref) }
                }
            }
        }
        Spacer(Modifier.height(12.dp))
        HubPrimaryCta(CmdIcons.Monitor, "Open Remote Desktop", onOpenRemoteDesktop)
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun TerminalHubSlide(
    state: AppUiState,
    activeShellCount: Int,
    onQuickLaunchShell: (ShellPreset) -> Unit,
    onOpenTerminalWindows: () -> Unit,
    onOpenTerminal: () -> Unit
) {
    val wb = LocalWorkbench.current
    val active = state.activeSession
    Column(modifier = Modifier.fillMaxSize(), verticalArrangement = Arrangement.SpaceBetween) {
        Column(modifier = Modifier.weight(1f).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Row(modifier = Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                SlideHeaderIcon(CmdIcons.Terminal, "Windows Terminal", "Direct ConPTY & open console windows", Modifier.weight(1f))
                HubStatusBadge(if (activeShellCount > 0) "$activeShellCount active" else "Ready", activeShellCount > 0)
            }
            Box(modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(wb.terminalBg).padding(14.dp)) {
                Text(
                    text = when {
                        active != null && state.sessionAlive -> "Active: ${active.title.ifBlank { active.shell }} (PID ${active.pid})"
                        state.sessions.isNotEmpty() -> "${state.sessions.size} open PC consoles available to attach"
                        else -> "PS C:\\Users\\${state.hostName.ifBlank { "PC" }}> Ready for commands"
                    },
                    color = wb.inkSecondary, fontFamily = FontFamily.Monospace, fontSize = 12.sp, maxLines = 2, overflow = TextOverflow.Ellipsis
                )
            }
            Text("Quick launch", color = wb.inkSecondary, fontSize = 12.sp, fontWeight = FontWeight.Medium)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                HubQuickChip("PowerShell", false) { onQuickLaunchShell(ShellPreset.POWERSHELL) }
                HubQuickChip("CMD", false) { onQuickLaunchShell(ShellPreset.CMD) }
                HubQuickChip("PC Windows", false) { onOpenTerminalWindows() }
            }
        }
        Spacer(Modifier.height(12.dp))
        HubPrimaryCta(CmdIcons.Terminal, "Open Terminal", onOpenTerminal)
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun FilesHubSlide(
    state: AppUiState,
    transferState: TransferUiState,
    onOpenFolderShortcut: (String) -> Unit,
    onOpenFiles: () -> Unit
) {
    val wb = LocalWorkbench.current
    Column(modifier = Modifier.fillMaxSize(), verticalArrangement = Arrangement.SpaceBetween) {
        Column(modifier = Modifier.weight(1f).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Row(modifier = Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                SlideHeaderIcon(CmdIcons.Folder, "File Manager", "Browse drives, preview & transfer", Modifier.weight(1f))
                HubStatusBadge(if (transferState.activeCount > 0) "${transferState.activeCount} active" else "Synced", transferState.activeCount > 0)
            }
            Box(modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(wb.canvas).padding(14.dp)) {
                Text(
                    text = state.filesState.currentPath.ifBlank { "Quick access to drives, Desktop, Downloads & Documents" },
                    color = wb.inkSecondary,
                    fontFamily = if (state.filesState.currentPath.isNotBlank()) FontFamily.Monospace else FontFamily.SansSerif,
                    fontSize = 12.sp, maxLines = 2, overflow = TextOverflow.Ellipsis
                )
            }
            Text("Quick jump", color = wb.inkSecondary, fontSize = 12.sp, fontWeight = FontWeight.Medium)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                listOf("Home", "C:\\", "Desktop", "Downloads", "Documents").forEach { target ->
                    HubQuickChip(target, false) { onOpenFolderShortcut(target) }
                }
            }
        }
        Spacer(Modifier.height(12.dp))
        HubPrimaryCta(CmdIcons.Folder, "Open File Manager", onOpenFiles)
    }
}

@Composable
private fun HubPrimaryCta(icon: ImageVector, label: String, onClick: () -> Unit) {
    val wb = LocalWorkbench.current
    Button(
        onClick = onClick, shape = RoundedCornerShape(14.dp),
        colors = ButtonDefaults.buttonColors(containerColor = wb.accent, contentColor = wb.onAccent),
        modifier = Modifier.fillMaxWidth().height(52.dp)
    ) {
        Icon(icon, null, modifier = Modifier.size(18.dp))
        Spacer(Modifier.width(8.dp))
        Text(label, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
    }
}

@Composable
private fun SlideHeaderIcon(icon: ImageVector, title: String, subtitle: String, modifier: Modifier = Modifier) {
    val wb = LocalWorkbench.current
    Row(modifier = modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Box(modifier = Modifier.size(44.dp).clip(RoundedCornerShape(12.dp)).background(wb.accentMuted), contentAlignment = Alignment.Center) {
            Icon(icon, null, tint = wb.accentText, modifier = Modifier.size(22.dp))
        }
        Column(modifier = Modifier.weight(1f)) {
            Text(title, color = wb.inkPrimary, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(subtitle, color = wb.inkSecondary, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable
private fun HubStatusBadge(text: String, highlighted: Boolean) {
    val wb = LocalWorkbench.current
    Box(modifier = Modifier.clip(RoundedCornerShape(10.dp)).background(if (highlighted) wb.live.copy(alpha = 0.16f) else wb.surfaceAlt).padding(horizontal = 10.dp, vertical = 4.dp)) {
        Text(text, color = if (highlighted) wb.liveText else wb.inkSecondary, fontSize = 11.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, softWrap = false)
    }
}

@Composable
private fun HubQuickChip(label: String, selected: Boolean, modifier: Modifier = Modifier, onClick: () -> Unit) {
    val wb = LocalWorkbench.current
    Box(
        modifier = modifier.height(40.dp).clip(RoundedCornerShape(20.dp))
            .background(if (selected) wb.accentMuted else wb.surfaceAlt).clickable(onClick = onClick).padding(horizontal = 14.dp),
        contentAlignment = Alignment.Center
    ) {
        Text(label, color = if (selected) wb.accentText else wb.inkPrimary, fontSize = 12.sp, fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
