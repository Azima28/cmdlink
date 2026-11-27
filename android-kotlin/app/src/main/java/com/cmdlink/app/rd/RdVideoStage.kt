package com.cmdlink.app.rd

import android.graphics.Matrix
import android.graphics.SurfaceTexture
import android.os.SystemClock
import android.view.Surface
import android.view.TextureView
import android.view.View
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.util.Locale
import kotlin.math.abs
import kotlin.math.hypot

private enum class TwoFingerMode { UNDECIDED, PINCH_PAN, SCROLL }

@Composable
internal fun ZoomResetPill(
    zoom: Float,
    visible: Boolean,
    splitDeckActive: Boolean,
    onReset: () -> Unit,
    modifier: Modifier = Modifier
) {
    var faded by remember { mutableStateOf(false) }
    LaunchedEffect(visible, zoom) {
        if (!visible) faded = false else { faded = false; delay(2800L); faded = true }
    }
    val pillAlpha by animateFloatAsState(if (faded) 0.62f else 1.0f, tween(250), label = "zoom_pill_alpha")
    val padMod = if (splitDeckActive) Modifier.padding(start = 10.dp, bottom = 10.dp)
    else Modifier.windowInsetsPadding(WindowInsets.navigationBars.union(WindowInsets.displayCutout)).padding(start = 14.dp, bottom = 14.dp)

    AnimatedVisibility(visible = visible, enter = fadeIn(tween(150)), exit = fadeOut(tween(150)), modifier = modifier.then(padMod)) {
        Row(
            modifier = Modifier.height(38.dp).alpha(pillAlpha).clip(RoundedCornerShape(19.dp))
                .background(Color(0xFF131822).copy(alpha = 0.92f)).border(1.dp, Color(0xFF334155), RoundedCornerShape(19.dp))
                .clickable(onClick = onReset).padding(horizontal = 14.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            Text(String.format(Locale.US, "%.1fx  Reset", zoom), color = Color(0xFFF1F5F9), fontFamily = FontFamily.Monospace, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
        }
    }
}

@Composable
internal fun VideoViewportStage(
    rdCtrl: RemoteDesktopController,
    rdState: RdUiState,
    isPortrait: Boolean,
    topSafeInsetPx: Float = 0f,
    bottomSafeInsetPx: Float = 0f
) {
    val haptics = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    val matrix = remember { Matrix() }

    val surfaceListener = remember(rdCtrl) {
        object : TextureView.SurfaceTextureListener {
            private var activeSurface: Surface? = null
            override fun onSurfaceTextureAvailable(st: SurfaceTexture, width: Int, height: Int) {
                activeSurface?.let { prev -> rdCtrl.detachSurfaceBlocking(prev); prev.release() }
                val surf = Surface(st); activeSurface = surf; rdCtrl.attachSurface(surf)
            }
            override fun onSurfaceTextureSizeChanged(st: SurfaceTexture, width: Int, height: Int) {}
            override fun onSurfaceTextureDestroyed(st: SurfaceTexture): Boolean {
                activeSurface?.let { surf -> rdCtrl.detachSurfaceBlocking(surf); surf.release() }
                activeSurface = null; return true
            }
            override fun onSurfaceTextureUpdated(st: SurfaceTexture) {}
        }
    }

    BoxWithConstraints(modifier = Modifier.fillMaxSize().background(Color.Black).clipToBounds()) {
        val boxW = constraints.maxWidth.toFloat().coerceAtLeast(1f)
        val boxH = constraints.maxHeight.toFloat().coerceAtLeast(1f)
        val geom = RdStageMath.computeStageGeometry(
            boxW = boxW,
            boxH = boxH,
            videoWidth = rdState.videoWidth,
            videoHeight = rdState.videoHeight,
            scaleMode = rdState.scaleMode,
            zoom = rdState.zoom,
            panX = rdState.panX,
            panY = rdState.panY,
            topSafeInsetPx = topSafeInsetPx,
            bottomSafeInsetPx = bottomSafeInsetPx
        )
        val isTrackpadStage = (!isPortrait || !rdState.portraitDeckEnabled || rdState.keyboardOpen) && rdState.cursorMode == RdCursorMode.TRACKPAD

        LaunchedEffect(boxW, boxH, geom.baseW, geom.baseH) {
            rdCtrl.updateViewportSize(boxW.toInt(), boxH.toInt())
            rdCtrl.updateStageMetrics(geom.boxW, geom.boxH, geom.baseW, geom.baseH)
        }

        val curState by rememberUpdatedState(rdState)
        val curGeom by rememberUpdatedState(geom)
        val curTrackpad by rememberUpdatedState(isTrackpadStage)

        AndroidView(
            factory = { ctx ->
                TextureView(ctx).apply {
                    isOpaque = false
                    surfaceTextureListener = surfaceListener
                    addOnLayoutChangeListener { v: View, _, _, _, _, _, _, _, _ ->
                        val tv = v as TextureView; val g = curGeom
                        val w = tv.width.toFloat(); val h = tv.height.toFloat()
                        if (w > 0f && h > 0f) {
                            matrix.reset(); matrix.setScale(g.vidDispW / w, g.vidDispH / h); matrix.postTranslate(g.vidLeft, g.vidTop)
                            tv.setTransform(matrix); tv.invalidate()
                        }
                    }
                }
            },
            update = { tv ->
                val w = tv.width.toFloat().takeIf { it > 0f } ?: geom.boxW
                val h = tv.height.toFloat().takeIf { it > 0f } ?: geom.boxH
                matrix.reset(); matrix.setScale(geom.vidDispW / w, geom.vidDispH / h); matrix.postTranslate(geom.vidLeft, geom.vidTop)
                tv.setTransform(matrix); tv.invalidate()
            },
            modifier = Modifier.fillMaxSize()
        )

        CursorPlaneOverlay(rdCtrl.cursorState, rdCtrl.clickRipple, rdState.dragHoldActive, geom)

        Box(
            modifier = Modifier.fillMaxSize().pointerInput(rdCtrl) {
                var lastTapMs = 0L; var lastTapPos = Offset.Zero
                awaitEachGesture {
                    val first = awaitFirstDown(requireUnconsumed = false)
                    val downMs = SystemClock.uptimeMillis(); val downPos = first.position; val trackpadNow = curTrackpad
                    val nearPrevTap = (downMs - lastTapMs) <= 270L && (downPos - lastTapPos).getDistance() <= 56f * density
                    var moved = false; var dragLatched = false; var longRightFired = false; var maxPtrs = 1
                    var prevNs = System.nanoTime(); var accX = 0f; var accY = 0f; var scrollAcc = 0f
                    var twoActive = false; var initSpan = 0f; var prevSpan = 0f
                    var startCent = Offset.Zero; var prevCent = Offset.Zero; var twoMode = TwoFingerMode.UNDECIDED
                    var completed = false

                    val holdJob = if (nearPrevTap) {
                        scope.launch {
                            delay(155L)
                            if (!dragLatched && maxPtrs == 1 && !longRightFired) {
                                dragLatched = true
                                if (!trackpadNow) { val (nx, ny) = RdStageMath.mapTouchToNorm(downPos.x, downPos.y, curGeom); rdCtrl.moveCursorAbsolute(nx, ny) }
                                haptics.performHapticFeedback(HapticFeedbackType.LongPress); rdCtrl.setDragHold(true)
                            }
                        }
                    } else {
                        scope.launch {
                            delay(380L)
                            if (!moved && maxPtrs == 1 && !dragLatched && !longRightFired) {
                                longRightFired = true; haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                                val (nx, ny) = if (trackpadNow) rdCtrl.currentCursorNorm() else RdStageMath.mapTouchToNorm(downPos.x, downPos.y, curGeom)
                                if (!trackpadNow) rdCtrl.moveCursorAbsolute(nx, ny)
                                rdCtrl.sendMouseButton(RdProtocol.BTN_RIGHT, RdProtocol.ACT_CLICK, nx, ny); rdCtrl.emitClickRipple(nx, ny, true)
                            }
                        }
                    }

                    try {
                        while (true) {
                            val ev = awaitPointerEvent()
                            val pressed = ev.changes.filter { it.pressed }
                            if (pressed.isEmpty()) break
                            maxPtrs = maxOf(maxPtrs, pressed.size)
                            val nowNs = System.nanoTime(); val dtSec = ((nowNs - prevNs) / 1e9f).coerceIn(0.002f, 0.08f); prevNs = nowNs

                            if (pressed.size >= 2) {
                                holdJob.cancel()
                                if (dragLatched) { dragLatched = false; rdCtrl.setDragHold(false) }
                                val p0 = pressed[0].position; val p1 = pressed[1].position
                                val curSpan = (p0 - p1).getDistance(); val curCent = (p0 + p1) * 0.5f
                                if (!twoActive) {
                                    twoActive = true; initSpan = curSpan; prevSpan = curSpan; startCent = curCent; prevCent = curCent; twoMode = TwoFingerMode.UNDECIDED
                                } else {
                                    val spanDelta = abs(curSpan - initSpan); val centDelta = curCent - startCent; val pan = curCent - prevCent
                                    if (twoMode == TwoFingerMode.UNDECIDED) {
                                        twoMode = when {
                                            spanDelta > 10f * density -> TwoFingerMode.PINCH_PAN
                                            abs(centDelta.y) > 10f * density && abs(centDelta.y) > abs(centDelta.x) * 1.35f -> TwoFingerMode.SCROLL
                                            (curGeom.canPanX || curGeom.canPanY) && centDelta.getDistance() > 10f * density -> TwoFingerMode.PINCH_PAN
                                            else -> TwoFingerMode.UNDECIDED
                                        }
                                    }
                                    if (twoMode == TwoFingerMode.SCROLL) {
                                        moved = true; scrollAcc += pan.y; val step = 16f * density
                                        while (abs(scrollAcc) >= step) { val d = if (scrollAcc > 0f) 1 else -1; rdCtrl.sendWheel(0, d * 120); scrollAcc -= d * step }
                                    } else if (twoMode == TwoFingerMode.PINCH_PAN) {
                                        moved = true; val g = curGeom; val st = curState
                                        val zf = if (prevSpan > 8f) (curSpan / prevSpan).coerceIn(0.6f, 1.6f) else 1f
                                        val nz = (st.zoom * zf).coerceIn(RdStageMath.MIN_ZOOM, RdStageMath.MAX_ZOOM); val zr = nz / st.zoom.coerceAtLeast(1f)
                                        val restMidY = g.vidTop + g.vidDispH * 0.5f - g.panY
                                        val ax = (g.panX + pan.x) * zr + (1f - zr) * (curCent.x - g.boxW * 0.5f)
                                        val ay = (g.panY + pan.y) * zr + (1f - zr) * (curCent.y - restMidY)
                                        rdCtrl.updateZoomPan(nz, ax, ay)
                                    }
                                    prevSpan = curSpan; prevCent = curCent
                                }
                                pressed.forEach { it.consume() }
                            } else {
                                val c = pressed[0]; val delta = c.positionChange()
                                if (maxPtrs >= 2) { c.consume(); continue }
                                if (!moved && !longRightFired && (c.position - downPos).getDistance() > viewConfiguration.touchSlop) {
                                    moved = true
                                    if (nearPrevTap && !dragLatched) {
                                        holdJob.cancel(); dragLatched = true
                                        if (!trackpadNow) { val (nx, ny) = RdStageMath.mapTouchToNorm(downPos.x, downPos.y, curGeom); rdCtrl.moveCursorAbsolute(nx, ny) }
                                        haptics.performHapticFeedback(HapticFeedbackType.LongPress); rdCtrl.setDragHold(true)
                                    } else if (!dragLatched) holdJob.cancel()
                                }
                                if (moved && !longRightFired && delta != Offset.Zero) {
                                    val g = curGeom
                                    if (trackpadNow) {
                                        val spd = hypot(delta.x, delta.y) / dtSec
                                        val t = ((spd - 220f * density) / (1530f * density)).coerceIn(0f, 1f)
                                        val gain = 1.1f * (1.0f + 1.55f * (t * t * (3f - 2f * t)))
                                        val scaleX = (65535f / maxOf(g.vidDispW, 320f)) * gain
                                        val scaleY = (65535f / maxOf(g.vidDispH, 320f)) * gain
                                        accX += delta.x * scaleX; accY += delta.y * scaleY
                                        val ix = accX.toInt(); val iy = accY.toInt()
                                        if (ix != 0 || iy != 0) {
                                            accX -= ix; accY -= iy; rdCtrl.moveCursorRelative(ix, iy, autoPan = false)
                                            val (nx, ny) = rdCtrl.currentCursorNorm(); rdCtrl.autoPanForCursor(nx, ny, g.boxW, g.boxH, g.baseW, g.baseH)
                                        }
                                    } else if (dragLatched) {
                                        val (nx, ny) = RdStageMath.mapTouchToNorm(c.position.x, c.position.y, g)
                                        rdCtrl.moveCursorAbsolute(nx, ny); rdCtrl.autoPanForCursor(nx, ny, g.boxW, g.boxH, g.baseW, g.baseH)
                                    } else if (g.canPanX || g.canPanY) {
                                        rdCtrl.updateZoomPan(curState.zoom, g.panX + delta.x, g.panY + delta.y)
                                    }
                                }
                                c.consume()
                            }
                        }
                        completed = true
                    } finally {
                        holdJob.cancel()
                        if (dragLatched) rdCtrl.setDragHold(false)
                        else if (completed && !moved && !longRightFired && (SystemClock.uptimeMillis() - downMs) <= 375L) {
                            val isRight = maxPtrs >= 2
                            val (nx, ny) = if (trackpadNow) rdCtrl.currentCursorNorm() else RdStageMath.mapTouchToNorm(downPos.x, downPos.y, curGeom)
                            if (!trackpadNow) rdCtrl.moveCursorAbsolute(nx, ny)
                            if (!isRight) { lastTapMs = SystemClock.uptimeMillis(); lastTapPos = downPos }
                            rdCtrl.sendMouseButton(if (isRight) RdProtocol.BTN_RIGHT else RdProtocol.BTN_LEFT, RdProtocol.ACT_CLICK, nx, ny)
                            rdCtrl.emitClickRipple(nx, ny, isRight)
                        }
                    }
                }
            }
        )
    }
}
