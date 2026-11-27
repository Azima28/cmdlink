package com.cmdlink.app.rd

import android.os.SystemClock
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.changedToUpIgnoreConsumed
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.cmdlink.app.ui.CmdIcons
import com.cmdlink.app.ui.LocalWorkbench
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.hypot

@Composable
fun TouchpadDeck(
    rdState: RdUiState,
    onOpenHub: () -> Unit,
    onOpenFiles: () -> Unit,
    onOpenTerminal: () -> Unit,
    onToggleKeyboard: () -> Unit,
    onToggleFullCanvas: () -> Unit,
    onOpenQuality: () -> Unit,
    onSendCtrlAltDel: () -> Unit,
    onSendShortcut: (key: String, ctrl: Boolean, alt: Boolean, shift: Boolean, win: Boolean) -> Unit,
    onPasteClipboard: () -> Unit,
    onMoveRelative: (dxNorm: Int, dyNorm: Int) -> Unit,
    onMouseButton: (button: Int, action: Int) -> Unit,
    onRightClickHoldFeedback: () -> Unit,
    onLeftClickFeedback: () -> Unit,
    onDragHoldChange: (Boolean) -> Unit,
    onWheelScroll: (dy: Int) -> Unit,
    modifier: Modifier = Modifier
) {
    val wb = LocalWorkbench.current
    val haptics = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    var showShortcuts by remember { mutableStateOf(false) }

    val curState by rememberUpdatedState(rdState)
    val curMove by rememberUpdatedState(onMoveRelative)
    val curBtn by rememberUpdatedState(onMouseButton)
    val curRightFeedback by rememberUpdatedState(onRightClickHoldFeedback)
    val curLeftFeedback by rememberUpdatedState(onLeftClickFeedback)
    val curDrag by rememberUpdatedState(onDragHoldChange)
    val curWheel by rememberUpdatedState(onWheelScroll)

    Column(modifier = modifier.fillMaxWidth().background(wb.canvas)) {
        HorizontalDivider(thickness = 1.dp, color = wb.border)
        Row(
            modifier = Modifier.fillMaxWidth().background(wb.surface).padding(horizontal = 8.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp)
        ) {
            Row(
                modifier = Modifier.weight(1f).clip(RoundedCornerShape(8.dp)).background(wb.canvas).border(1.dp, wb.border, RoundedCornerShape(8.dp)).padding(2.dp),
                horizontalArrangement = Arrangement.spacedBy(2.dp)
            ) {
                DeckNavPill("Hub", selected = false, Modifier.weight(1f), onOpenHub)
                DeckNavPill("Screen", selected = true, Modifier.weight(1f)) {}
                DeckNavPill("Files", selected = false, Modifier.weight(1f), onOpenFiles)
                DeckNavPill("Term", selected = false, Modifier.weight(1f), onOpenTerminal)
            }
            DeckIconBtn(CmdIcons.Keyboard, "Keyboard", rdState.keyboardOpen, onToggleKeyboard)
            Box {
                DeckIconBtn(CmdIcons.Shortcuts, "Shortcuts", showShortcuts) { showShortcuts = true }
                DropdownMenu(expanded = showShortcuts, onDismissRequest = { showShortcuts = false }, containerColor = wb.surface) {
                    DropdownMenuItem(text = { Text("Ctrl + Alt + Del", color = wb.danger, fontWeight = FontWeight.SemiBold) }, onClick = { showShortcuts = false; onSendCtrlAltDel() })
                    DropdownMenuItem(text = { Text("Alt + Tab", color = wb.inkPrimary) }, onClick = { showShortcuts = false; onSendShortcut("tab", false, true, false, false) })
                    DropdownMenuItem(text = { Text("Win + D (Desktop)", color = wb.inkPrimary) }, onClick = { showShortcuts = false; onSendShortcut("d", false, false, false, true) })
                    DropdownMenuItem(text = { Text("Esc", color = wb.inkPrimary) }, onClick = { showShortcuts = false; onSendShortcut("escape", false, false, false, false) })
                    DropdownMenuItem(text = { Text("Paste Phone Clipboard", color = wb.inkPrimary, fontWeight = FontWeight.Medium) }, onClick = { showShortcuts = false; onPasteClipboard() })
                }
            }
            DeckIconBtn(CmdIcons.Tune, "Display and quality", false, onOpenQuality)
            DeckIconBtn(CmdIcons.Expand, "Full screen", false, onToggleFullCanvas)
        }
        HorizontalDivider(thickness = 1.dp, color = wb.border)

        Row(modifier = Modifier.fillMaxWidth().weight(1f).padding(horizontal = 8.dp, vertical = 6.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            val padTick = Color(0xFF283448)
            val padInk = Color(0xFFB3C2D8)
            Box(
                modifier = Modifier.weight(1f).fillMaxHeight().clip(RoundedCornerShape(10.dp)).background(Color(0xFF0B0F16))
                    .border(if (rdState.dragHoldActive) 1.5.dp else 1.dp, if (rdState.dragHoldActive) wb.accent else wb.borderInteractive, RoundedCornerShape(10.dp))
                    .pointerInput(Unit) {
                        var lastTapUpMs = 0L; var lastTapPos = Offset.Zero
                        awaitEachGesture {
                            val firstDown = awaitFirstDown(requireUnconsumed = false)
                            val downMs = SystemClock.uptimeMillis(); val downPos = firstDown.position
                            val tapHold = (downMs - lastTapUpMs) <= 270L && (downPos - lastTapPos).getDistance() <= 56f * density
                            var dragLatched = false; var longRightFired = false; var moved = false; var maxPtrs = 1
                            var prevNs = System.nanoTime(); var accX = 0f; var accY = 0f; var scrollAcc = 0f
                            val holdJob = if (tapHold) {
                                scope.launch {
                                    delay(150L)
                                    if (!dragLatched && maxPtrs == 1 && !longRightFired) {
                                        dragLatched = true
                                        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                                        curDrag(true)
                                    }
                                }
                            } else {
                                scope.launch {
                                    delay(380L)
                                    if (!moved && maxPtrs == 1 && !dragLatched && !longRightFired) {
                                        longRightFired = true
                                        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                                        curBtn(RdProtocol.BTN_RIGHT, RdProtocol.ACT_CLICK)
                                        curRightFeedback()
                                    }
                                }
                            }
                            var completed = false

                            try {
                                while (true) {
                                    val ev = awaitPointerEvent()
                                    val pressed = ev.changes.filter { it.pressed }
                                    if (pressed.isEmpty()) break
                                    maxPtrs = maxOf(maxPtrs, pressed.size)
                                    val nowNs = System.nanoTime()
                                    val dtSec = ((nowNs - prevNs) / 1e9f).coerceIn(0.002f, 0.08f)
                                    prevNs = nowNs
                                    if (pressed.size >= 2) {
                                        holdJob.cancel()
                                        if (dragLatched) { dragLatched = false; curDrag(false) }
                                        val avgDy = pressed.map { it.positionChange().y }.average().toFloat()
                                        if (abs(avgDy) > 0.2f) {
                                            moved = true; scrollAcc += avgDy; val step = 16f * density
                                            while (abs(scrollAcc) >= step) { val d = if (scrollAcc > 0f) 1 else -1; curWheel(d * 120); scrollAcc -= d * step }
                                        }
                                        pressed.forEach { it.consume() }
                                    } else {
                                        val c = pressed[0]; val delta = c.positionChange()
                                        if (maxPtrs >= 2) { c.consume(); continue }
                                        if (!moved && !longRightFired && (c.position - downPos).getDistance() > viewConfiguration.touchSlop) {
                                            moved = true
                                            if (tapHold && !dragLatched) {
                                                holdJob.cancel(); dragLatched = true; haptics.performHapticFeedback(HapticFeedbackType.LongPress); curDrag(true)
                                            } else if (!dragLatched) {
                                                holdJob.cancel()
                                            }
                                        }
                                        if (moved && !longRightFired && delta != Offset.Zero) {
                                            val spd = hypot(delta.x, delta.y) / dtSec
                                            val t = ((spd - 220f * density) / (1530f * density)).coerceIn(0f, 1f)
                                            val zoomDiv = curState.zoom.coerceIn(1f, 6f)
                                            val aspectRatio = if (curState.videoWidth > 0 && curState.videoHeight > 0) {
                                                (curState.videoWidth.toFloat() / curState.videoHeight.toFloat()).coerceIn(0.25f, 4.0f)
                                            } else {
                                                1.0f
                                            }
                                            val scaleX = (65535f / maxOf(size.width.toFloat() * zoomDiv, 320f)) * 1.05f * (1.0f + 1.55f * (t * t * (3f - 2f * t)))
                                            val scaleY = scaleX * aspectRatio
                                            accX += delta.x * scaleX; accY += delta.y * scaleY
                                            val ix = accX.toInt(); val iy = accY.toInt()
                                            if (ix != 0 || iy != 0) { accX -= ix; accY -= iy; curMove(ix, iy) }
                                        }
                                        c.consume()
                                    }
                                }
                                completed = true
                            } finally {
                                holdJob.cancel()
                                if (dragLatched) {
                                    curDrag(false)
                                } else if (completed && !moved && !longRightFired && (SystemClock.uptimeMillis() - downMs) <= 375L) {
                                    if (maxPtrs >= 2) {
                                        curBtn(RdProtocol.BTN_RIGHT, RdProtocol.ACT_CLICK)
                                        curRightFeedback()
                                    } else {
                                        lastTapUpMs = SystemClock.uptimeMillis()
                                        lastTapPos = downPos
                                        curBtn(RdProtocol.BTN_LEFT, RdProtocol.ACT_CLICK)
                                        curLeftFeedback()
                                    }
                                }
                            }
                        }
                    }
            ) {
                Canvas(modifier = Modifier.fillMaxSize()) {
                    val m = 12.dp.toPx(); val l = 10.dp.toPx(); val w = size.width; val h = size.height
                    for ((ox, oy, dx, dy) in listOf(floatArrayOf(m, m, l, l), floatArrayOf(w - m, m, -l, l), floatArrayOf(m, h - m, l, -l), floatArrayOf(w - m, h - m, -l, -l))) {
                        drawLine(padTick, Offset(ox, oy), Offset(ox + dx, oy), 1.5f)
                        drawLine(padTick, Offset(ox, oy), Offset(ox, oy + dy), 1.5f)
                    }
                }
                if (rdState.dragHoldActive) {
                    Box(modifier = Modifier.align(Alignment.TopCenter).padding(top = 10.dp).clip(RoundedCornerShape(6.dp)).background(wb.accent).clickable { onDragHoldChange(false) }.padding(horizontal = 10.dp, vertical = 4.dp)) {
                        Text("Dragging", color = wb.onAccent, fontFamily = FontFamily.SansSerif, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
                    }
                }
                Text("Tap: Click  |  Hold / 2-Tap: Right  |  2-Drag: Scroll", color = padInk, fontFamily = FontFamily.SansSerif, fontSize = 10.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.align(Alignment.BottomCenter).padding(horizontal = 8.dp, vertical = 8.dp))
            }

            Box(
                modifier = Modifier.width(44.dp).fillMaxHeight().clip(RoundedCornerShape(10.dp)).background(Color(0xFF101621)).border(1.dp, wb.borderInteractive, RoundedCornerShape(10.dp))
                    .pointerInput(Unit) {
                        awaitEachGesture {
                            awaitFirstDown(requireUnconsumed = false)
                            var accum = 0f; val step = 16f * density
                            while (true) {
                                val c = awaitPointerEvent().changes.firstOrNull() ?: break
                                if (c.changedToUpIgnoreConsumed() || !c.pressed) break
                                accum += c.positionChange().y
                                while (abs(accum) >= step) {
                                    val dir = if (accum > 0f) 1 else -1
                                    curWheel(dir * 120); haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove); accum -= dir * step
                                }
                                c.consume()
                            }
                        }
                    },
                contentAlignment = Alignment.TopCenter
            ) {
                Canvas(modifier = Modifier.fillMaxSize()) {
                    val step = 14.dp.toPx(); var y = 26.dp.toPx()
                    while (y < size.height - 12.dp.toPx()) { drawLine(Color(0xFF334155), Offset(10.dp.toPx(), y), Offset(size.width - 10.dp.toPx(), y), 1.5f); y += step }
                }
                Text("Scroll", color = padInk, fontFamily = FontFamily.SansSerif, fontSize = 9.sp, fontWeight = FontWeight.Medium, modifier = Modifier.padding(top = 6.dp))
            }
        }

        Row(modifier = Modifier.fillMaxWidth().padding(start = 8.dp, end = 8.dp, bottom = 8.dp).navigationBarsPadding(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            var leftPressed by remember { mutableStateOf(false) }
            val leftActive = leftPressed || rdState.dragHoldActive
            Box(
                modifier = Modifier.weight(1.45f).height(48.dp).clip(RoundedCornerShape(9.dp))
                    .background(if (leftActive) wb.accent else wb.surfaceAlt).border(1.dp, if (leftActive) wb.accent else wb.borderInteractive, RoundedCornerShape(9.dp))
                    .pointerInput(Unit) {
                        awaitEachGesture {
                            awaitFirstDown(requireUnconsumed = false); leftPressed = true; curBtn(RdProtocol.BTN_LEFT, RdProtocol.ACT_DOWN)
                            try {
                                while (awaitPointerEvent().changes.any { it.pressed }) {}
                            } finally {
                                leftPressed = false; curBtn(RdProtocol.BTN_LEFT, RdProtocol.ACT_UP)
                            }
                        }
                    },
                contentAlignment = Alignment.Center
            ) { Text("Left", color = if (leftActive) wb.onAccent else wb.inkPrimary, fontFamily = FontFamily.SansSerif, fontSize = 13.sp, fontWeight = FontWeight.SemiBold) }
            Box(
                modifier = Modifier.weight(0.65f).height(48.dp).clip(RoundedCornerShape(9.dp)).background(wb.surface).border(1.dp, wb.borderInteractive, RoundedCornerShape(9.dp))
                    .clickable { onMouseButton(RdProtocol.BTN_MIDDLE, RdProtocol.ACT_CLICK) },
                contentAlignment = Alignment.Center
            ) { Text("Middle", color = wb.inkSecondary, fontFamily = FontFamily.SansSerif, fontSize = 12.sp, fontWeight = FontWeight.SemiBold) }
            Box(
                modifier = Modifier.weight(1f).height(48.dp).clip(RoundedCornerShape(9.dp)).background(wb.surfaceAlt).border(1.dp, wb.borderInteractive, RoundedCornerShape(9.dp))
                    .clickable { onMouseButton(RdProtocol.BTN_RIGHT, RdProtocol.ACT_CLICK); onRightClickHoldFeedback() },
                contentAlignment = Alignment.Center
            ) { Text("Right", color = wb.inkPrimary, fontFamily = FontFamily.SansSerif, fontSize = 13.sp, fontWeight = FontWeight.SemiBold) }
        }
    }
}

@Composable
private fun DeckNavPill(label: String, selected: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val wb = LocalWorkbench.current
    Box(
        modifier = modifier.height(44.dp).clip(RoundedCornerShape(6.dp)).background(if (selected) wb.accent else Color.Transparent).clickable(enabled = !selected, onClick = onClick),
        contentAlignment = Alignment.Center
    ) { Text(label, color = if (selected) wb.onAccent else wb.inkSecondary, fontSize = 11.sp, fontWeight = FontWeight.SemiBold, maxLines = 1) }
}

@Composable
private fun DeckIconBtn(icon: ImageVector, desc: String, active: Boolean, onClick: () -> Unit) {
    val wb = LocalWorkbench.current
    Box(
        modifier = Modifier.size(44.dp).clip(RoundedCornerShape(8.dp)).background(if (active) wb.accent else wb.surfaceAlt)
            .border(1.dp, if (active) wb.accent else wb.borderInteractive, RoundedCornerShape(8.dp)).clickable(onClick = onClick),
        contentAlignment = Alignment.Center
    ) { Icon(icon, desc, tint = if (active) wb.onAccent else wb.inkPrimary, modifier = Modifier.size(18.dp)) }
}
