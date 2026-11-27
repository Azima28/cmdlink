package com.cmdlink.app.rd

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import com.cmdlink.app.data.DeviceRuntimeStatus
import com.cmdlink.app.data.HostConnection
import com.cmdlink.app.data.SavedLaptop
import com.cmdlink.app.data.SessionInfo
import com.cmdlink.app.data.ShellPreset
import com.cmdlink.app.ui.CmdIcons
import kotlinx.coroutines.delay
import kotlin.math.roundToInt

internal enum class IslandPanel { NONE, MORE, WINDOWS }
internal enum class IslandWindowsTab { DEVICES, TERMINAL }

internal val ISLAND_BG = Color(0xFF05070B)
internal val ISLAND_SURFACE = Color(0xFF0E131D)
internal val ISLAND_SURFACE_ALT = Color(0xFF151C2B)
internal val ISLAND_BORDER_IDLE = Color(0xFF283449)
internal val ISLAND_INK_PRIMARY = Color(0xFFF8FAFC)
internal val ISLAND_INK_SECONDARY = Color(0xFFA0AEC0)
internal val ISLAND_ACCENT = Color(0xFF2563EB)
internal val ISLAND_ACCENT_TEXT = Color(0xFFFFFFFF)
internal val ISLAND_LIVE = Color(0xFF34D399)
internal val ISLAND_DANGER_BG = Color(0xFF2B1116)
internal val ISLAND_DANGER_BORDER = Color(0xFF7F2D38)
internal val ISLAND_DANGER_INK = Color(0xFFFCA5A5)
internal val ISLAND_SPECULAR_BORDER: Brush = Brush.verticalGradient(
    colors = listOf(Color(0x38FFFFFF), Color(0x14FFFFFF), Color(0x24FFFFFF))
)

@Composable
internal fun DynamicIslandHud(
    rdState: RdUiState,
    activePanel: IslandPanel,
    windowsTab: IslandWindowsTab,
    savedLaptops: List<SavedLaptop>,
    deviceStatuses: Map<String, DeviceRuntimeStatus>,
    activeConnection: HostConnection?,
    sessions: List<SessionInfo>,
    loadingSessions: Boolean,
    creatingSession: Boolean,
    onPanelChange: (IslandPanel) -> Unit,
    onWindowsTabChange: (IslandWindowsTab) -> Unit,
    onToggleKeyboard: () -> Unit,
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
    onProbeDevices: () -> Unit,
    onSwitchDevice: (SavedLaptop) -> Unit,
    onRefreshTerminals: () -> Unit,
    onOpenTerminalSession: (SessionInfo) -> Unit,
    onQuickLaunchTerminal: (ShellPreset) -> Unit,
    onOpenHub: () -> Unit,
    onOpenTerminal: () -> Unit,
    onExitRemoteScreen: () -> Unit,
    onTopSafeInsetPxChanged: (Float) -> Unit,
    showCapsule: Boolean = true,
    windowsUserLabel: String = "",
    onSwitchWindowsUser: () -> Unit = {},
    modifier: Modifier = Modifier
) {
    val density = LocalDensity.current
    var interactionTick by remember { mutableIntStateOf(0) }
    var isFaded by remember { mutableStateOf(false) }
    var isDragging by remember { mutableStateOf(false) }
    var dragTargetX by remember { mutableFloatStateOf(0f) }
    var capsuleWidthPx by remember { mutableFloatStateOf(with(density) { 176.dp.toPx() }) }

    LaunchedEffect(activePanel, rdState.keyboardOpen, interactionTick, isDragging) {
        if (activePanel != IslandPanel.NONE || rdState.keyboardOpen || isDragging) isFaded = false
        else { isFaded = false; delay(4000L); isFaded = true }
    }
    LaunchedEffect(showCapsule) { if (!showCapsule) onTopSafeInsetPxChanged(0f) }
    DisposableEffect(Unit) { onDispose { onTopSafeInsetPxChanged(0f) } }

    val idleAlpha by animateFloatAsState(
        targetValue = if (isFaded && activePanel == IslandPanel.NONE && !isDragging) 0.68f else 1.0f,
        animationSpec = tween(durationMillis = 300),
        label = "island_idle_alpha"
    )
    val animOffsetX by animateFloatAsState(
        targetValue = dragTargetX,
        animationSpec = if (isDragging) snap() else spring(Spring.DampingRatioMediumBouncy, Spring.StiffnessMediumLow),
        label = "island_drag_x"
    )

    BoxWithConstraints(
        modifier = modifier
            .fillMaxSize()
            .windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
            .padding(top = 8.dp, start = 12.dp, end = 12.dp)
    ) {
        val innerWidthPx = with(density) { maxWidth.toPx() }
        val exitReservePx = with(density) { (44.dp + 8.dp).toPx() }
        val halfFreePx = ((innerWidthPx - capsuleWidthPx) * 0.5f).coerceAtLeast(0f)
        val maxDragRightPx = halfFreePx
        val minDragLeftPx = (exitReservePx - (innerWidthPx - capsuleWidthPx) * 0.5f).coerceAtMost(maxDragRightPx)
        val panelMaxW = minOf(maxWidth, 356.dp)
        val maxPanelDragPx = with(density) { ((maxWidth - panelMaxW) * 0.5f).coerceAtLeast(0.dp).toPx() }
        LaunchedEffect(minDragLeftPx, maxDragRightPx) { dragTargetX = dragTargetX.coerceIn(minDragLeftPx, maxDragRightPx) }

        val dotColor = when {
            rdState.error != null && !rdState.connected -> Color(0xFFF87171)
            rdState.isPaused -> Color(0xFF94A3B8)
            rdState.connected -> ISLAND_LIVE
            else -> Color(0xFF60A5FA)
        }

        Box(
            modifier = Modifier
                .align(Alignment.TopStart)
                .size(44.dp)
                .alpha(idleAlpha)
                .shadow(14.dp, CircleShape, clip = false, ambientColor = Color.Black, spotColor = Color.Black)
                .clip(CircleShape)
                .background(ISLAND_BG)
                .border(0.75.dp, ISLAND_SPECULAR_BORDER, CircleShape)
                .clickable(onClick = onExitRemoteScreen),
            contentAlignment = Alignment.Center
        ) {
            Icon(CmdIcons.Back, "Exit remote desktop", tint = ISLAND_INK_PRIMARY, modifier = Modifier.size(19.dp))
        }

        val capsuleShape = RoundedCornerShape(26.dp)
        if (showCapsule) {
            Column(modifier = Modifier.align(Alignment.TopCenter), horizontalAlignment = Alignment.CenterHorizontally) {
                Row(
                    modifier = Modifier
                        .offset { IntOffset(animOffsetX.coerceIn(minDragLeftPx, maxDragRightPx).roundToInt(), 0) }
                        .onGloballyPositioned { coords ->
                            capsuleWidthPx = coords.size.width.toFloat()
                            onTopSafeInsetPxChanged(coords.positionInRoot().y + coords.size.height + with(density) { 4.dp.toPx() })
                        }
                        .height(48.dp)
                        .alpha(idleAlpha)
                        .shadow(14.dp, capsuleShape, clip = false, ambientColor = Color.Black, spotColor = Color.Black)
                        .clip(capsuleShape)
                        .background(ISLAND_BG)
                        .border(0.75.dp, ISLAND_SPECULAR_BORDER, capsuleShape)
                        .pointerInput(minDragLeftPx, maxDragRightPx) {
                            detectHorizontalDragGestures(
                                onDragStart = { isDragging = true; interactionTick++ },
                                onDragEnd = { isDragging = false; interactionTick++ },
                                onDragCancel = { isDragging = false; interactionTick++ },
                                onHorizontalDrag = { ch, dx ->
                                    ch.consume()
                                    dragTargetX = (dragTargetX + dx).coerceIn(minDragLeftPx, maxDragRightPx)
                                }
                            )
                        }
                        .padding(start = 10.dp, end = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(2.dp)
                ) {
                    Box(
                        modifier = Modifier.width(20.dp).height(44.dp).pointerInput(Unit) {
                            detectTapGestures(onDoubleTap = { dragTargetX = 0f; interactionTick++ })
                        },
                        contentAlignment = Alignment.Center
                    ) {
                        Box(modifier = Modifier.size(7.dp).clip(CircleShape).background(dotColor))
                    }
                    IslandCapsuleButton(CmdIcons.IslandMoreSliders, "More controls", activePanel == IslandPanel.MORE) {
                        interactionTick++
                        onPanelChange(if (activePanel == IslandPanel.MORE) IslandPanel.NONE else IslandPanel.MORE)
                    }
                    IslandCapsuleButton(CmdIcons.IslandWorkspaceGrid, "Devices and terminals", activePanel == IslandPanel.WINDOWS) {
                        interactionTick++
                        onPanelChange(if (activePanel == IslandPanel.WINDOWS) IslandPanel.NONE else IslandPanel.WINDOWS)
                    }
                    IslandCapsuleButton(CmdIcons.IslandKeyboard, "Virtual PC keyboard", rdState.keyboardOpen) {
                        interactionTick++
                        if (activePanel != IslandPanel.NONE) onPanelChange(IslandPanel.NONE)
                        onToggleKeyboard()
                    }
                }

                AnimatedVisibility(
                    visible = activePanel != IslandPanel.NONE,
                    enter = fadeIn(tween(170)) +
                        expandVertically(
                            animationSpec = spring(Spring.DampingRatioMediumBouncy, Spring.StiffnessMediumLow),
                            expandFrom = Alignment.Top
                        ) +
                        scaleIn(
                            animationSpec = spring(Spring.DampingRatioMediumBouncy, Spring.StiffnessMediumLow),
                            initialScale = 0.94f
                        ),
                    exit = fadeOut(tween(130)) +
                        shrinkVertically(animationSpec = tween(160), shrinkTowards = Alignment.Top) +
                        scaleOut(animationSpec = tween(130), targetScale = 0.95f)
                ) {
                    Box(
                        modifier = Modifier
                            .offset { IntOffset(animOffsetX.coerceIn(-maxPanelDragPx, maxPanelDragPx).roundToInt(), 0) }
                            .padding(top = 8.dp)
                    ) {
                        when (activePanel) {
                            IslandPanel.MORE -> DynamicIslandMorePanel(
                                rdState, onSelectScaleMode, onSelectPreset, onSetCursorMode, onSelectOrientation,
                                onSelectMonitor, onSetPortraitDeck, onToggleAutoSizeVirtualDisplay,
                                onToggleAudio, onToggleClipboardSync,
                                onTogglePrivacyScreen, onSendCtrlAltDel, onSendShortcut, onPasteClipboard,
                                onOpenGestureGuide, onResetZoom, onToggleTheme,
                                onCollapse = { onPanelChange(IslandPanel.NONE) }, onRecenter = { dragTargetX = 0f },
                                onExitRemoteScreen = onExitRemoteScreen,
                                windowsUserLabel = windowsUserLabel,
                                onSwitchWindowsUser = onSwitchWindowsUser
                            )
                            IslandPanel.WINDOWS -> DynamicIslandWindowsPanel(
                                windowsTab, onWindowsTabChange, savedLaptops, deviceStatuses, activeConnection,
                                rdState.hostName, sessions, loadingSessions, creatingSession, onProbeDevices,
                                onSwitchDevice, onRefreshTerminals, onOpenTerminalSession, onQuickLaunchTerminal,
                                onOpenHub, onOpenTerminal, onCollapse = { onPanelChange(IslandPanel.NONE) },
                                onRecenter = { dragTargetX = 0f }
                            )
                            IslandPanel.NONE -> Unit
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun IslandCapsuleButton(icon: ImageVector, contentDesc: String, active: Boolean, onClick: () -> Unit) {
    Box(
        modifier = Modifier.size(44.dp).clip(CircleShape).background(if (active) ISLAND_ACCENT else Color.Transparent).clickable(onClick = onClick),
        contentAlignment = Alignment.Center
    ) { Icon(icon, contentDesc, tint = ISLAND_INK_PRIMARY, modifier = Modifier.size(19.dp)) }
}
