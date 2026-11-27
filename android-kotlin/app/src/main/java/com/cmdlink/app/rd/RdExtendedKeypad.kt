package com.cmdlink.app.rd

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.input.pointer.pointerInput
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private val KEYPAD_BG = Color(0xFF14161B)
private val KEYCAP_BG = Color(0xFF252932)
private val KEYCAP_PRESSED = Color(0xFF343A46)
private val KEYCAP_ALT = Color(0xFF1E222B)
private val KEYCAP_BORDER = Color(0xFF323844)
private val KEYCAP_COBALT = Color(0xFF2563EB)
private val KEYCAP_COBALT_BORDER = Color(0xFF60A5FA)
private val KEYCAP_INK = Color(0xFFF3F5F8)

@Composable
internal fun RdExtendedKeypad(
    numpadMode: Boolean,
    onToggleNumpad: () -> Unit,
    onKey: (String) -> Unit,
    onRightClickAtCursor: () -> Unit,
    onPasteOrCtrlV: () -> Unit,
    modifier: Modifier = Modifier
) {
    val gap = 4.dp
    Row(
        modifier = modifier
            .fillMaxWidth()
            .background(KEYPAD_BG)
            .padding(horizontal = 6.dp, vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(5.dp)
    ) {
        // Left 3x4 block: F1-F12 or Numpad
        Column(modifier = Modifier.weight(3.0f), verticalArrangement = Arrangement.spacedBy(gap)) {
            if (!numpadMode) {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(gap)) {
                    PadTextKey("F1", Modifier.weight(1f)) { onKey("f1") }
                    PadTextKey("F2", Modifier.weight(1f)) { onKey("f2") }
                    PadTextKey("F3", Modifier.weight(1f)) { onKey("f3") }
                }
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(gap)) {
                    PadTextKey("F4", Modifier.weight(1f)) { onKey("f4") }
                    PadTextKey("F5", Modifier.weight(1f)) { onKey("f5") }
                    PadTextKey("F6", Modifier.weight(1f)) { onKey("f6") }
                }
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(gap)) {
                    PadTextKey("F7", Modifier.weight(1f)) { onKey("f7") }
                    PadTextKey("F8", Modifier.weight(1f)) { onKey("f8") }
                    PadTextKey("F9", Modifier.weight(1f)) { onKey("f9") }
                }
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(gap)) {
                    PadTextKey("F10", Modifier.weight(1f), fontSize = 10.sp) { onKey("f10") }
                    PadTextKey("F11", Modifier.weight(1f), fontSize = 10.sp) { onKey("f11") }
                    PadTextKey("F12", Modifier.weight(1f), fontSize = 10.sp) { onKey("f12") }
                }
            } else {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(gap)) {
                    PadTextKey("7", Modifier.weight(1f), fontSize = 13.sp) { onKey("num7") }
                    PadTextKey("8", Modifier.weight(1f), fontSize = 13.sp) { onKey("num8") }
                    PadTextKey("9", Modifier.weight(1f), fontSize = 13.sp) { onKey("num9") }
                }
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(gap)) {
                    PadTextKey("4", Modifier.weight(1f), fontSize = 13.sp) { onKey("num4") }
                    PadTextKey("5", Modifier.weight(1f), fontSize = 13.sp) { onKey("num5") }
                    PadTextKey("6", Modifier.weight(1f), fontSize = 13.sp) { onKey("num6") }
                }
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(gap)) {
                    PadTextKey("1", Modifier.weight(1f), fontSize = 13.sp) { onKey("num1") }
                    PadTextKey("2", Modifier.weight(1f), fontSize = 13.sp) { onKey("num2") }
                    PadTextKey("3", Modifier.weight(1f), fontSize = 13.sp) { onKey("num3") }
                }
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(gap)) {
                    PadTextKey("0", Modifier.weight(1f), fontSize = 13.sp) { onKey("num0") }
                    PadTextKey(".", Modifier.weight(1f), fontSize = 13.sp) { onKey("num.") }
                    PadTextKey("NumLk", Modifier.weight(1f), fontSize = 9.sp) { onKey("numlock") }
                }
            }
        }

        // Middle 2-col block
        Column(modifier = Modifier.weight(2.1f), verticalArrangement = Arrangement.spacedBy(gap)) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(gap)) {
                PadIconKey(RdKeyboardIcons.RightClickMouse, "Right click", Modifier.weight(1f), altTone = true) { onRightClickAtCursor() }
                PadIconKey(RdKeyboardIcons.BackspaceKey, "Backspace", Modifier.weight(1f), repeatable = true) { onKey("backspace") }
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(gap)) {
                PadIconKey(RdKeyboardIcons.ScreenshotCam, "Print Screen", Modifier.weight(1f)) { onKey("prtscr") }
                PadIconKey(RdKeyboardIcons.ReturnKey, "Enter", Modifier.weight(1f), altTone = true) { onKey("enter") }
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(gap)) {
                PadTextKey("Paste", Modifier.weight(1f), fontSize = 10.sp) { onPasteOrCtrlV() }
                PadTextKey("Menu", Modifier.weight(1f), fontSize = 10.sp) { onKey("apps") }
            }
            PadTextKey(
                label = if (numpadMode) "F1-F12" else "Number Keys",
                modifier = Modifier.fillMaxWidth(),
                accent = numpadMode,
                fontSize = 9.5.sp
            ) { onToggleNumpad() }
        }

        // Math operator column
        Column(modifier = Modifier.weight(0.78f), verticalArrangement = Arrangement.spacedBy(gap)) {
            PadTextKey("/", Modifier.fillMaxWidth(), altTone = true, fontSize = 13.sp) { onKey("num/") }
            PadTextKey("*", Modifier.fillMaxWidth(), altTone = true, fontSize = 13.sp) { onKey("num*") }
            PadTextKey("-", Modifier.fillMaxWidth(), altTone = true, fontSize = 13.sp) { onKey("num-") }
            PadTextKey("+", Modifier.fillMaxWidth(), altTone = true, fontSize = 13.sp) { onKey("num+") }
        }

        // Right 3x4 Navigation & Arrows cluster
        Column(modifier = Modifier.weight(3.0f), verticalArrangement = Arrangement.spacedBy(gap)) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(gap)) {
                PadTextKey("Home", Modifier.weight(1f), fontSize = 9.5.sp) { onKey("home") }
                PadIconKey(RdKeyboardIcons.ArrowUp, "Up", Modifier.weight(1f), repeatable = true) { onKey("up") }
                PadTextKey("PgUp", Modifier.weight(1f), fontSize = 9.5.sp) { onKey("pgup") }
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(gap)) {
                PadIconKey(RdKeyboardIcons.ArrowLeft, "Left", Modifier.weight(1f), repeatable = true) { onKey("left") }
                PadTextKey("Space", Modifier.weight(1f), fontSize = 9.5.sp) { onKey("space") }
                PadIconKey(RdKeyboardIcons.ArrowRight, "Right", Modifier.weight(1f), repeatable = true) { onKey("right") }
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(gap)) {
                PadTextKey("End", Modifier.weight(1f), fontSize = 10.sp) { onKey("end") }
                PadIconKey(RdKeyboardIcons.ArrowDown, "Down", Modifier.weight(1f), repeatable = true) { onKey("down") }
                PadTextKey("PgDn", Modifier.weight(1f), fontSize = 9.5.sp) { onKey("pgdn") }
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(gap)) {
                PadTextKey("Ins", Modifier.weight(1f), fontSize = 10.sp) { onKey("insert") }
                PadTextKey("Del", Modifier.weight(1f), repeatable = true, fontSize = 10.sp) { onKey("delete") }
                PadTextKey("Enter", Modifier.weight(1f), altTone = true, fontSize = 9.5.sp) { onKey("enter") }
            }
        }
    }
}

@Composable
private fun PadTextKey(
    label: String,
    modifier: Modifier,
    accent: Boolean = false,
    altTone: Boolean = false,
    repeatable: Boolean = false,
    fontSize: TextUnit = 11.sp,
    onClick: () -> Unit
) {
    PadKeyShell(modifier, accent, altTone, repeatable, onClick) {
        Text(
            text = label,
            color = KEYCAP_INK,
            fontSize = fontSize,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Clip
        )
    }
}

@Composable
private fun PadIconKey(
    icon: ImageVector,
    contentDesc: String,
    modifier: Modifier,
    altTone: Boolean = false,
    repeatable: Boolean = false,
    onClick: () -> Unit
) {
    PadKeyShell(modifier, accent = false, altTone = altTone, repeatable = repeatable, onClick = onClick) {
        Icon(icon, contentDesc, tint = KEYCAP_INK, modifier = Modifier.size(17.dp))
    }
}

@Composable
private fun PadKeyShell(
    modifier: Modifier,
    accent: Boolean,
    altTone: Boolean,
    repeatable: Boolean,
    onClick: () -> Unit,
    content: @Composable () -> Unit
) {
    val scope = rememberCoroutineScope()
    val curClick by rememberUpdatedState(onClick)
    var pressed by remember { mutableStateOf(false) }

    val bg = when {
        accent -> KEYCAP_COBALT
        pressed -> KEYCAP_PRESSED
        altTone -> KEYCAP_ALT
        else -> KEYCAP_BG
    }
    val border = if (accent) KEYCAP_COBALT_BORDER else KEYCAP_BORDER
    val shape = RoundedCornerShape(8.dp)

    val touchMod = if (repeatable) {
        Modifier.pointerInput(Unit) {
            awaitEachGesture {
                awaitFirstDown(requireUnconsumed = false)
                pressed = true
                curClick()
                val job: Job = scope.launch {
                    delay(340L)
                    while (true) {
                        curClick()
                        delay(65L)
                    }
                }
                waitForUpOrCancellation()
                job.cancel()
                pressed = false
            }
        }
    } else {
        Modifier.clickable(onClick = onClick)
    }

    Box(
        modifier = modifier
            .height(43.dp)
            .clip(shape)
            .background(bg)
            .border(0.75.dp, border, shape)
            .then(touchMod)
            .padding(horizontal = 1.dp),
        contentAlignment = Alignment.Center
    ) { content() }
}
