package com.cmdlink.app.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutLinearInEasing
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.sign

private const val AUTO_DISMISS_MS = 3200L
private const val UPWARD_FLING_PX_PER_SEC = -600f
private const val RETURN_DOWN_VELOCITY_PX_PER_SEC = 600f
private const val HORIZONTAL_FLING_PX_PER_SEC = 700f

@Composable
fun BannerOverlay(
    bannerMessage: String?,
    bannerSeq: Long,
    onDismiss: (Long) -> Unit,
    modifier: Modifier = Modifier
) {
    val wb = LocalWorkbench.current
    val density = LocalDensity.current
    val latestOnDismiss by rememberUpdatedState(onDismiss)

    var lastMessage by remember { mutableStateOf(bannerMessage.orEmpty()) }
    var lastSeq by remember { mutableLongStateOf(bannerSeq) }
    var swipedOutSeq by remember { mutableLongStateOf(-1L) }
    var wasActive by remember { mutableStateOf(false) }

    val isActive = bannerMessage != null
    val currentSeq = if (isActive) bannerSeq else lastSeq
    val currentMessage = bannerMessage ?: lastMessage

    SideEffect {
        if (bannerMessage != null) {
            lastMessage = bannerMessage
            lastSeq = bannerSeq
        }
    }

    LaunchedEffect(isActive, bannerSeq) {
        wasActive = isActive
    }

    val visible = isActive && swipedOutSeq != bannerSeq
    val topEnterSlidePx = with(density) { 28.dp.roundToPx() }

    Box(
        modifier = modifier
            .fillMaxWidth()
            .statusBarsPadding()
            .padding(top = 62.dp, start = 16.dp, end = 16.dp),
        contentAlignment = Alignment.TopCenter
    ) {
        AnimatedVisibility(
            visible = visible,
            enter = slideInVertically(
                animationSpec = spring(
                    dampingRatio = Spring.DampingRatioLowBouncy,
                    stiffness = Spring.StiffnessMediumLow
                ),
                initialOffsetY = { -it - topEnterSlidePx }
            ) + fadeIn(animationSpec = tween(durationMillis = 180)),
            exit = if (swipedOutSeq == currentSeq) {
                ExitTransition.None
            } else {
                fadeOut(animationSpec = tween(durationMillis = 160)) + slideOutVertically(
                    animationSpec = tween(durationMillis = 180, easing = FastOutLinearInEasing),
                    targetOffsetY = { -it - topEnterSlidePx }
                )
            }
        ) {
            val activeSeq = currentSeq
            val displayMessage = currentMessage
            val replacedInPlace = remember(activeSeq) { wasActive }

            key(activeSeq) {
                val scope = rememberCoroutineScope()
                val animX = remember { Animatable(0f) }
                val animY = remember { Animatable(0f) }

                var dragX by remember { mutableFloatStateOf(0f) }
                var dragY by remember { mutableFloatStateOf(0f) }
                var isDragging by remember { mutableStateOf(false) }
                var isInteracting by remember { mutableStateOf(false) }
                var isDismissing by remember { mutableStateOf(false) }
                var settleJob by remember { mutableStateOf<Job?>(null) }
                var bannerWidthPx by remember { mutableFloatStateOf(0f) }
                var bannerHeightPx by remember { mutableFloatStateOf(0f) }

                val vertThresholdPx = with(density) { 36.dp.toPx() }
                val horizThresholdPx = with(density) { 76.dp.toPx() }
                val maxDownResistPx = with(density) { 18.dp.toPx() }
                val offscreenPadPx = with(density) { 48.dp.toPx() }
                val topClearancePx = with(density) { 140.dp.toPx() }
                val nearCenterHorizPx = with(density) { 16.dp.toPx() }
                val fallbackWidthPx = with(density) { 320.dp.toPx() }
                val fallbackHeightPx = with(density) { 64.dp.toPx() }
                val vFadeRangePx = maxOf(bannerHeightPx * 1.25f, with(density) { 84.dp.toPx() })
                val hFadeRangePx = maxOf(bannerWidthPx * 0.65f, with(density) { 160.dp.toPx() })
                val nudgePx = with(density) { 12.dp.toPx() }

                LaunchedEffect(Unit) {
                    if (replacedInPlace && !isInteracting && !isDismissing) {
                        settleJob?.cancel()
                        settleJob = scope.launch {
                            animY.snapTo(-nudgePx)
                            animY.animateTo(
                                targetValue = 0f,
                                animationSpec = spring(
                                    dampingRatio = Spring.DampingRatioMediumBouncy,
                                    stiffness = Spring.StiffnessMedium
                                )
                            )
                        }
                    }
                }

                LaunchedEffect(isActive, activeSeq, isInteracting, isDismissing) {
                    if (isActive && !isInteracting && !isDismissing) {
                        delay(AUTO_DISMISS_MS)
                        if (!isDismissing) {
                            isDismissing = true
                            latestOnDismiss(activeSeq)
                        }
                    }
                }

                fun triggerTapDismiss() {
                    if (!isActive || isDismissing) return
                    isDismissing = true
                    isInteracting = false
                    settleJob?.cancel()
                    latestOnDismiss(activeSeq)
                }

                fun launchSpringBack(currX: Float, currY: Float, vx: Float, vy: Float) {
                    settleJob = scope.launch {
                        animX.snapTo(currX)
                        animY.snapTo(currY)
                        isDragging = false
                        val spec = spring<Float>(
                            dampingRatio = Spring.DampingRatioMediumBouncy,
                            stiffness = Spring.StiffnessMedium
                        )
                        launch { if (animX.value != 0f) animX.animateTo(0f, spec, initialVelocity = vx) }
                        launch { if (animY.value != 0f) animY.animateTo(0f, spec, initialVelocity = vy) }
                    }
                }

                val currentOffsetX = if (isDragging) dragX else animX.value
                val currentOffsetY = if (isDragging) dragY else animY.value
                val hFade = (abs(currentOffsetX) / hFadeRangePx).coerceIn(0f, 1f)
                val vFade = if (currentOffsetY < 0f) (abs(currentOffsetY) / vFadeRangePx).coerceIn(0f, 1f) else 0f
                val dragAlpha = (1f - maxOf(hFade, vFade)).coerceIn(0f, 1f)

                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .widthIn(max = 460.dp)
                        .pointerInput(activeSeq) {
                            awaitEachGesture {
                                val down = awaitFirstDown(
                                    requireUnconsumed = false,
                                    pass = PointerEventPass.Initial
                                )
                                if (isDismissing) return@awaitEachGesture

                                isInteracting = true
                                settleJob?.cancel()

                                val baseX = if (isDragging) dragX else animX.value
                                val baseY = if (isDragging) dragY else animY.value
                                val rawBaseY = if (baseY > 0f) unmapVerticalDrag(baseY, maxDownResistPx) else baseY
                                val velocityTracker = VelocityTracker()
                                velocityTracker.addPosition(down.uptimeMillis, down.position)

                                var totalDx = 0f
                                var totalDy = 0f
                                var lockedAxis = 0
                                val touchSlop = viewConfiguration.touchSlop
                                var completedDrag = false

                                try {
                                    while (true) {
                                        val event = awaitPointerEvent(PointerEventPass.Initial)
                                        val change = event.changes.firstOrNull { it.id == down.id } ?: break
                                        if (!change.pressed) {
                                            velocityTracker.addPosition(change.uptimeMillis, change.position)
                                            if (lockedAxis != 0) event.changes.forEach { it.consume() }
                                            break
                                        }
                                        val delta = change.positionChange()
                                        velocityTracker.addPosition(change.uptimeMillis, change.position)

                                        if (lockedAxis == 0) {
                                            totalDx += delta.x
                                            totalDy += delta.y
                                            val absX = abs(totalDx)
                                            val absY = abs(totalDy)
                                            if (absX > touchSlop || absY > touchSlop) {
                                                lockedAxis = if (absX > absY) 1 else 2
                                                isDragging = true
                                                event.changes.forEach { it.consume() }
                                                if (lockedAxis == 1) {
                                                    dragX = baseX + totalDx
                                                    dragY = baseY
                                                } else {
                                                    dragX = baseX
                                                    dragY = mapVerticalDrag(rawBaseY + totalDy, maxDownResistPx)
                                                }
                                            }
                                        } else {
                                            event.changes.forEach { it.consume() }
                                            if (lockedAxis == 1) {
                                                totalDx += delta.x
                                                dragX = baseX + totalDx
                                            } else {
                                                totalDy += delta.y
                                                dragY = mapVerticalDrag(rawBaseY + totalDy, maxDownResistPx)
                                            }
                                        }
                                    }

                                    if (lockedAxis != 0) {
                                        completedDrag = true
                                        val vel = velocityTracker.calculateVelocity()
                                        val currX = dragX
                                        val currY = dragY
                                        isInteracting = false

                                        if (lockedAxis == 1) {
                                            val flingDismiss = abs(vel.x) > HORIZONTAL_FLING_PX_PER_SEC &&
                                                (vel.x * currX >= 0f || abs(currX) < nearCenterHorizPx)
                                            val distDismiss = abs(currX) >= horizThresholdPx &&
                                                !(abs(vel.x) > HORIZONTAL_FLING_PX_PER_SEC && vel.x * currX < 0f)

                                            if (flingDismiss || distDismiss) {
                                                isDismissing = true
                                                val dir = if (abs(vel.x) > HORIZONTAL_FLING_PX_PER_SEC) {
                                                    sign(vel.x)
                                                } else if (currX >= 0f) 1f else -1f
                                                val offscreenW = (if (bannerWidthPx > 0f) bannerWidthPx else fallbackWidthPx) + offscreenPadPx
                                                val targetX = dir * offscreenW
                                                settleJob = scope.launch {
                                                    animX.snapTo(currX)
                                                    animY.snapTo(currY)
                                                    isDragging = false
                                                    animX.animateTo(
                                                        targetValue = targetX,
                                                        animationSpec = tween(durationMillis = 180, easing = FastOutLinearInEasing),
                                                        initialVelocity = vel.x
                                                    )
                                                    wasActive = false
                                                    swipedOutSeq = activeSeq
                                                    latestOnDismiss(activeSeq)
                                                }
                                            } else {
                                                launchSpringBack(currX, currY, vel.x, vel.y)
                                            }
                                        } else {
                                            val flingUpDismiss = vel.y < UPWARD_FLING_PX_PER_SEC && currY <= maxDownResistPx
                                            val distUpDismiss = currY <= -vertThresholdPx && vel.y <= RETURN_DOWN_VELOCITY_PX_PER_SEC

                                            if (flingUpDismiss || distUpDismiss) {
                                                isDismissing = true
                                                val offscreenH = (if (bannerHeightPx > 0f) bannerHeightPx else fallbackHeightPx) + topClearancePx
                                                val targetY = -offscreenH
                                                settleJob = scope.launch {
                                                    animX.snapTo(currX)
                                                    animY.snapTo(currY)
                                                    isDragging = false
                                                    animY.animateTo(
                                                        targetValue = targetY,
                                                        animationSpec = tween(durationMillis = 170, easing = FastOutLinearInEasing),
                                                        initialVelocity = vel.y.coerceAtMost(0f)
                                                    )
                                                    wasActive = false
                                                    swipedOutSeq = activeSeq
                                                    latestOnDismiss(activeSeq)
                                                }
                                            } else {
                                                launchSpringBack(currX, currY, vel.x, vel.y)
                                            }
                                        }
                                    }
                                } finally {
                                    if (!completedDrag) {
                                        isInteracting = false
                                        val currX = if (isDragging) dragX else animX.value
                                        val currY = if (isDragging) dragY else animY.value
                                        if (!isDismissing && (isDragging || currX != 0f || currY != 0f)) {
                                            launchSpringBack(currX, currY, 0f, 0f)
                                        } else {
                                            isDragging = false
                                        }
                                    }
                                }
                            }
                        }
                ) {
                    Surface(
                        shape = RoundedCornerShape(14.dp),
                        color = wb.surfaceAlt,
                        border = BorderStroke(1.dp, wb.borderInteractive),
                        shadowElevation = 8.dp,
                        modifier = Modifier
                            .fillMaxWidth()
                            .onSizeChanged { sz ->
                                bannerWidthPx = sz.width.toFloat()
                                bannerHeightPx = sz.height.toFloat()
                            }
                            .graphicsLayer {
                                translationX = currentOffsetX
                                translationY = currentOffsetY
                                alpha = dragAlpha
                            }
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable(enabled = isActive && !isDismissing, onClick = ::triggerTapDismiss)
                                .padding(start = 14.dp, end = 6.dp, top = 7.dp, bottom = 9.dp),
                            horizontalAlignment = Alignment.CenterHorizontally
                        ) {
                            Box(
                                modifier = Modifier
                                    .width(28.dp)
                                    .height(3.dp)
                                    .clip(CircleShape)
                                    .background(wb.inkSecondary.copy(alpha = 0.35f))
                            )
                            Spacer(Modifier.height(5.dp))
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(10.dp)
                            ) {
                                Box(
                                    modifier = Modifier
                                        .size(8.dp)
                                        .clip(CircleShape)
                                        .background(wb.accent)
                                )
                                Text(
                                    text = displayMessage,
                                    color = wb.inkPrimary,
                                    fontSize = 13.sp,
                                    lineHeight = 17.sp,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.weight(1f)
                                )
                                Box(
                                    modifier = Modifier
                                        .size(36.dp)
                                        .clip(CircleShape)
                                        .clickable(
                                            enabled = isActive && !isDismissing,
                                            role = Role.Button,
                                            onClickLabel = "Dismiss notification",
                                            onClick = ::triggerTapDismiss
                                        )
                                        .semantics { contentDescription = "Dismiss notification" },
                                    contentAlignment = Alignment.Center
                                ) {
                                    Icon(
                                        imageVector = CmdIcons.Close,
                                        contentDescription = null,
                                        tint = wb.inkSecondary,
                                        modifier = Modifier.size(15.dp)
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

private fun mapVerticalDrag(rawY: Float, maxDownResistPx: Float): Float {
    if (rawY <= 0f) return rawY
    return maxDownResistPx * (rawY / (rawY + maxDownResistPx * 3f))
}

private fun unmapVerticalDrag(mappedY: Float, maxDownResistPx: Float): Float {
    if (mappedY <= 0f) return mappedY
    val safe = mappedY.coerceAtMost(maxDownResistPx * 0.99f)
    return (3f * maxDownResistPx * safe) / (maxDownResistPx - safe)
}
