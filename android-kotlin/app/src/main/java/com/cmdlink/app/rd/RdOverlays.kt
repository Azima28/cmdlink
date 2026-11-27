package com.cmdlink.app.rd

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.cmdlink.app.ui.LocalWorkbench
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.StateFlow
import kotlin.math.roundToInt

@Composable
internal fun CursorPlaneOverlay(
    cursorFlow: StateFlow<CursorOverlayState>,
    rippleFlow: StateFlow<ClickRippleEvent?>,
    dragHoldActive: Boolean,
    geom: StageGeometry
) {
    val cursor by cursorFlow.collectAsState()
    val ripple by rippleFlow.collectAsState()
    val wb = LocalWorkbench.current
    val accent = wb.accent
    val rippleColor = wb.accentText
    val rippleAnim = remember { Animatable(1f) }
    var activeRipple by remember { mutableStateOf<ClickRippleEvent?>(null) }

    LaunchedEffect(ripple?.id) {
        val current = ripple ?: return@LaunchedEffect
        activeRipple = current
        rippleAnim.snapTo(0f)
        rippleAnim.animateTo(1f, tween(durationMillis = 340, easing = FastOutSlowInEasing))
        activeRipple = null
    }

    Canvas(modifier = Modifier.fillMaxSize()) {
        if (geom.vidDispW <= 1f || geom.vidDispH <= 1f) return@Canvas
        val rEvent = activeRipple
        if (rEvent != null && rippleAnim.value < 1f) {
            val t = rippleAnim.value
            val alpha = (1f - t).coerceIn(0f, 1f)
            val (rx, ry) = RdStageMath.normToStage(rEvent.normX, rEvent.normY, geom)
            if (rEvent.isRightClick) {
                val outerR = (7.dp + 24.dp * t).toPx()
                drawCircle(Color.Black.copy(alpha = alpha * 0.55f), radius = outerR, center = Offset(rx, ry), style = Stroke(width = 4.dp.toPx()))
                drawCircle(rippleColor.copy(alpha = alpha), radius = outerR, center = Offset(rx, ry), style = Stroke(width = 2.2.dp.toPx()))
                drawCircle(rippleColor.copy(alpha = alpha * 0.65f), radius = outerR * 0.58f, center = Offset(rx, ry), style = Stroke(width = 1.5.dp.toPx()))
            } else {
                val r = (5.dp + 15.dp * t).toPx()
                drawCircle(Color.Black.copy(alpha = alpha * 0.45f), radius = r, center = Offset(rx, ry), style = Stroke(width = 3.dp.toPx()))
                drawCircle(rippleColor.copy(alpha = alpha * 0.9f), radius = r, center = Offset(rx, ry), style = Stroke(width = 1.8.dp.toPx()))
            }
        }

        if (!cursor.visible) return@Canvas
        val (cx, cy) = RdStageMath.normToStage(cursor.x, cursor.y, geom)
        val bmp = cursor.bitmap
        if (bmp != null) {
            val scale = (density * 0.72f).coerceIn(0.65f, 1.85f)
            val dstW = (bmp.width * scale).roundToInt().coerceAtLeast(10)
            val dstH = (bmp.height * scale).roundToInt().coerceAtLeast(10)
            val ox = (cx - cursor.hotX * scale).roundToInt()
            val oy = (cy - cursor.hotY * scale).roundToInt()
            drawImage(bmp, dstOffset = IntOffset(ox, oy), dstSize = IntSize(dstW, dstH))
        } else {
            val s = 14.dp.toPx()
            val p = Path().apply {
                moveTo(cx, cy); lineTo(cx, cy + s * 1.15f); lineTo(cx + s * 0.34f, cy + s * 0.85f)
                lineTo(cx + s * 0.6f, cy + s * 1.32f); lineTo(cx + s * 0.78f, cy + s * 1.22f)
                lineTo(cx + s * 0.52f, cy + s * 0.76f); lineTo(cx + s * 0.92f, cy + s * 0.76f); close()
            }
            drawPath(p, Color.Black, style = Stroke(width = 3.0f))
            drawPath(p, Color.White)
        }
        if (dragHoldActive) {
            val r = 20.dp.toPx()
            drawCircle(Color.Black.copy(alpha = 0.65f), radius = r, center = Offset(cx, cy), style = Stroke(width = 3.5f))
            drawCircle(accent, radius = r, center = Offset(cx, cy), style = Stroke(width = 2f))
        }
    }
}

private data class OverlayMsg(val title: String, val body: String, val retry: Boolean, val spin: Boolean, val danger: Boolean = false)

@Composable
internal fun HostOverlayLayer(rdState: RdUiState, onRetry: () -> Unit, onOpenFiles: () -> Unit, onOpenTerminal: () -> Unit) {
    val wb = LocalWorkbench.current
    var consentRemaining by remember(rdState.consentPending, rdState.consentTimeoutSec) { mutableIntStateOf(rdState.consentTimeoutSec) }
    LaunchedEffect(rdState.consentPending, rdState.consentTimeoutSec) {
        if (!rdState.consentPending) return@LaunchedEffect
        consentRemaining = rdState.consentTimeoutSec
        while (consentRemaining > 0) { delay(1000L); consentRemaining-- }
    }
    val msg = when {
        rdState.consentDeniedReason != null -> OverlayMsg("Access Denied on PC", rdState.consentDeniedReason, true, false, danger = true)
        rdState.consentPending -> OverlayMsg("Approval Required", if (consentRemaining > 0) "Waiting for approval on PC... (${consentRemaining}s)" else "Waiting for approval on PC...", false, true)
        rdState.connecting && !rdState.connected -> OverlayMsg("Connecting Desktop", "Negotiating hardware video stream...", false, true)
        rdState.error != null && !rdState.connected -> OverlayMsg("Stream Disconnected", rdState.error, true, false)
        rdState.hostState == "uac_or_locked" -> OverlayMsg("Protected Windows Screen", "Protected Windows screen - unlock PC or enable System Service Mode for Lock Screen/UAC.", true, false)
        rdState.hostState == "no_display" -> OverlayMsg("No Active Display", "No active Windows monitor detected. The display may be asleep, disconnected, or in a locked session.", true, false)
        rdState.hostState == "encoder_error" -> OverlayMsg("Video Encoder Error", rdState.hostStateDetail.ifBlank { "The PC video encoder encountered an error." }, true, false, danger = true)
        rdState.hostState == "paused_by_host" -> OverlayMsg("Stream Paused by Host", rdState.hostStateDetail.ifBlank { "Screen sharing is temporarily paused on your PC." }, false, false)
        else -> return
    }
    val borderColor = if (msg.danger) wb.danger.copy(alpha = 0.65f) else wb.borderInteractive
    Box(modifier = Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.72f)).padding(20.dp), contentAlignment = Alignment.Center) {
        Column(
            modifier = Modifier.widthIn(max = 360.dp).fillMaxWidth().clip(RoundedCornerShape(14.dp))
                .background(wb.surface).border(1.dp, borderColor, RoundedCornerShape(14.dp)).padding(16.dp),
            horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(10.dp)
        ) {
            if (msg.spin) CircularProgressIndicator(color = wb.accent, strokeWidth = 2.5.dp, modifier = Modifier.size(26.dp))
            Text(msg.title, color = if (msg.danger) wb.danger else wb.inkPrimary, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
            Text(msg.body, color = wb.inkSecondary, fontSize = 12.sp, lineHeight = 17.sp, textAlign = TextAlign.Center)
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (msg.retry) {
                    Button(onClick = onRetry, colors = ButtonDefaults.buttonColors(wb.accent, wb.onAccent), shape = RoundedCornerShape(8.dp), contentPadding = PaddingValues(horizontal = 6.dp), modifier = Modifier.weight(1f).height(44.dp)) {
                        Text("Retry", fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, softWrap = false)
                    }
                }
                OutlinedButton(onClick = onOpenFiles, border = BorderStroke(1.dp, wb.borderInteractive), shape = RoundedCornerShape(8.dp), contentPadding = PaddingValues(horizontal = 6.dp), modifier = Modifier.weight(1f).height(44.dp)) {
                    Text("Files", color = wb.inkPrimary, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, softWrap = false)
                }
                OutlinedButton(onClick = onOpenTerminal, border = BorderStroke(1.dp, wb.borderInteractive), shape = RoundedCornerShape(8.dp), contentPadding = PaddingValues(horizontal = 6.dp), modifier = Modifier.weight(1f).height(44.dp)) {
                    Text("Terminal", color = wb.inkPrimary, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, softWrap = false)
                }
            }
        }
    }
}
