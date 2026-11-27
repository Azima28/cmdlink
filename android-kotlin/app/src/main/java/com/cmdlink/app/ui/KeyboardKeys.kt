package com.cmdlink.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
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
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

@Composable
internal fun HoldableModKey(
    label: String,
    level: ModLevel,
    globalPin: Boolean,
    onTap: () -> Unit,
    onLongHoldLock: () -> Unit,
    modifier: Modifier = Modifier
) {
    val wb = LocalWorkbench.current
    val scope = rememberCoroutineScope()
    val curOnTap by rememberUpdatedState(onTap)
    val curOnLock by rememberUpdatedState(onLongHoldLock)
    var pressing by remember { mutableStateOf(false) }

    val locked = level == ModLevel.LOCKED || (level == ModLevel.ONE_SHOT && globalPin)
    val oneShot = level == ModLevel.ONE_SHOT && !globalPin
    val bg = when {
        locked -> wb.accent
        oneShot -> wb.accentMuted
        pressing -> wb.surfaceAlt
        else -> wb.keyCapBg
    }
    val fg = when {
        locked -> wb.onAccent
        oneShot -> wb.accentText
        else -> wb.inkPrimary
    }

    Box(
        modifier = modifier
            .height(33.dp)
            .clip(RoundedCornerShape(8.dp))
            .background(bg)
            .pointerInput(Unit) {
                awaitEachGesture {
                    var lockJob: Job? = null
                    try {
                        awaitFirstDown(requireUnconsumed = false)
                        pressing = true
                        var longTriggered = false
                        lockJob = scope.launch {
                            delay(380L)
                            longTriggered = true
                            curOnLock()
                        }
                        val up = waitForUpOrCancellation()
                        if (up != null && !longTriggered) {
                            curOnTap()
                        }
                    } finally {
                        lockJob?.cancel()
                        pressing = false
                    }
                }
            }
            .padding(horizontal = 4.dp),
        contentAlignment = Alignment.Center
    ) {
        Text(label, color = fg, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Clip)
        if (locked) {
            Box(Modifier.align(Alignment.BottomCenter).padding(bottom = 2.dp).size(12.dp, 2.dp).background(wb.onAccent.copy(alpha = 0.8f)))
        }
    }
}

@Composable
internal fun DrawerToggleKey(label: String, active: Boolean, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val wb = LocalWorkbench.current
    Box(
        modifier = modifier
            .height(33.dp)
            .clip(RoundedCornerShape(8.dp))
            .background(if (active) wb.accentMuted else wb.keyCapBg)
            .clickable(onClick = onClick)
            .padding(horizontal = 4.dp),
        contentAlignment = Alignment.Center
    ) {
        Text(
            text = label,
            color = if (active) wb.accentText else wb.inkPrimary,
            fontSize = 12.sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Clip
        )
    }
}

@Composable
internal fun ActionKey(
    label: String,
    modifier: Modifier = Modifier,
    accent: Boolean = false,
    danger: Boolean = false,
    repeatable: Boolean = false,
    onFire: () -> Unit
) {
    val wb = LocalWorkbench.current
    val scope = rememberCoroutineScope()
    val curOnFire by rememberUpdatedState(onFire)
    var pressed by remember { mutableStateOf(false) }

    val bg = when {
        pressed && danger -> wb.danger.copy(alpha = 0.28f)
        pressed -> wb.accentMuted
        danger -> wb.danger.copy(alpha = 0.14f)
        accent -> wb.accentMuted
        else -> wb.keyCapBg
    }
    val fg = when {
        danger -> wb.danger
        accent -> wb.accentText
        else -> wb.inkPrimary
    }

    val touchMod = if (repeatable) {
        Modifier.pointerInput(Unit) {
            awaitEachGesture {
                var repeatJob: Job? = null
                try {
                    awaitFirstDown(requireUnconsumed = false)
                    pressed = true
                    curOnFire()
                    repeatJob = scope.launch {
                        delay(360L)
                        while (isActive) {
                            curOnFire()
                            delay(65L)
                        }
                    }
                    waitForUpOrCancellation()
                } finally {
                    repeatJob?.cancel()
                    pressed = false
                }
            }
        }
    } else {
        Modifier.clickable { curOnFire() }
    }

    Box(
        modifier = modifier
            .height(32.dp)
            .clip(RoundedCornerShape(8.dp))
            .background(bg)
            .then(touchMod)
            .padding(horizontal = 2.dp),
        contentAlignment = Alignment.Center
    ) {
        Text(
            text = label,
            color = fg,
            fontFamily = FontFamily.Monospace,
            fontSize = 11.sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Clip
        )
    }
}
