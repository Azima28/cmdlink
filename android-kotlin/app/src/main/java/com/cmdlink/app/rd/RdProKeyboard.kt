package com.cmdlink.app.rd

import android.content.Context
import android.text.InputType
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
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
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.SoftwareKeyboardController
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import com.cmdlink.app.ui.ModLevel
import com.cmdlink.app.ui.ModifierState
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private val DOCK_BG = Color(0xFF14161B)
private val DOCK_BORDER = Color(0xFF282D37)
private val BAR_KEY_BG = Color(0xFF252932)
private val BAR_KEY_PRESSED = Color(0xFF343A46)
private val BAR_KEY_BORDER = Color(0xFF333945)
private val BAR_COBALT = Color(0xFF2563EB)
private val BAR_ONESHOT_BG = Color(0xFF1D3A7A)
private val BAR_INK = Color(0xFFF3F5F8)

private val SHIFTED_SYMBOLS = mapOf(
    '!' to '1', '@' to '2', '#' to '3', '$' to '4', '%' to '5', '^' to '6',
    '&' to '7', '*' to '8', '(' to '9', ')' to '0', '_' to '-', '+' to '=',
    '{' to '[', '}' to ']', '|' to '\\', ':' to ';', '"' to '\'', '<' to ',',
    '>' to '.', '?' to '/', '~' to '`'
)

@Composable
internal fun RdProKeyboard(
    onSendKeyAction: (key: String, ctrl: Boolean, alt: Boolean, shift: Boolean, win: Boolean, action: Int) -> Unit,
    onSendText: (String) -> Unit,
    onRightClickAtCursor: () -> Unit,
    onPasteOrCtrlV: () -> Unit,
    onClose: () -> Unit,
    onHeightPxChanged: (Float) -> Unit,
    modifier: Modifier = Modifier
) {
    val haptics = LocalHapticFeedback.current
    val density = LocalDensity.current
    val imeCtrl = LocalSoftwareKeyboardController.current

    var extendedKeypadOpen by remember { mutableStateOf(false) }
    var numpadMode by remember { mutableStateOf(false) }
    var mods by remember { mutableStateOf(ModifierState()) }
    var imeViewRef by remember { mutableStateOf<ImeBridgeView?>(null) }
    var imeWasVisible by remember { mutableStateOf(false) }
    var imeArmReady by remember { mutableStateOf(false) }
    var barHeightPx by remember { mutableFloatStateOf(0f) }
    var totalDockHeightPx by remember { mutableFloatStateOf(0f) }

    val imeBottomPx = WindowInsets.ime.getBottom(density)
    val unionBottomPx = maxOf(imeBottomPx, WindowInsets.navigationBars.getBottom(density))

    fun dispatchKey(key: String, extraShift: Boolean = false) {
        val withAltGr = mods.altGrActive
        if (withAltGr) onSendKeyAction("ralt", false, false, false, false, RdProtocol.KEY_DOWN)
        onSendKeyAction(key, mods.ctrlActive, mods.altActive, mods.shiftActive || extraShift, mods.winActive, RdProtocol.KEY_PRESS)
        if (withAltGr) onSendKeyAction("ralt", false, false, false, false, RdProtocol.KEY_UP)
        if (mods.hasAny) mods = mods.clearOneShots()
    }

    fun handleCommittedText(raw: String) {
        if (raw.isEmpty()) return
        val anyMod = mods.hasAny
        if (raw == "\n") { dispatchKey("enter"); return }
        if (anyMod && raw.length == 1) {
            val ch = raw[0]
            when {
                ch == ' ' -> dispatchKey("space")
                ch in 'a'..'z' || ch in 'A'..'Z' || ch in '0'..'9' || ch in "-=,.;/`[\\]'" ->
                    dispatchKey(ch.lowercaseChar().toString())
                SHIFTED_SYMBOLS.containsKey(ch) ->
                    dispatchKey(SHIFTED_SYMBOLS[ch]!!.toString(), extraShift = true)
                else -> { onSendText(raw); mods = mods.clearOneShots() }
            }
            return
        }
        if (raw.contains('\n')) {
            val parts = raw.split('\n')
            parts.forEachIndexed { idx, chunk ->
                if (chunk.isNotEmpty()) onSendText(chunk)
                if (idx < parts.lastIndex) dispatchKey("enter")
            }
        } else onSendText(raw)
        if (anyMod) mods = mods.clearOneShots()
    }

    val curCommit by rememberUpdatedState(::handleCommittedText)
    val curDelete by rememberUpdatedState { count: Int -> repeat(count.coerceAtLeast(1)) { dispatchKey("backspace") } }
    val curHwKey by rememberUpdatedState { mapped: String -> dispatchKey(mapped) }
    val curOnClose by rememberUpdatedState(onClose)

    LaunchedEffect(extendedKeypadOpen, imeViewRef) {
        imeWasVisible = false
        imeArmReady = false
        if (!extendedKeypadOpen) {
            requestShowIme(imeViewRef, imeCtrl)
            delay(260L)
            imeArmReady = true
        } else {
            hideIme(imeViewRef, imeCtrl)
        }
    }
    LaunchedEffect(imeBottomPx, extendedKeypadOpen, imeArmReady) {
        if (!extendedKeypadOpen && imeArmReady) {
            if (imeBottomPx > 120) imeWasVisible = true
            else if (imeWasVisible && imeBottomPx == 0) curOnClose()
        }
    }
    LaunchedEffect(extendedKeypadOpen, imeBottomPx, unionBottomPx, barHeightPx, totalDockHeightPx) {
        val h = if (!extendedKeypadOpen) (if (imeBottomPx > 0) imeBottomPx.toFloat() else unionBottomPx.toFloat()) + barHeightPx
        else totalDockHeightPx
        if (h > 0f) onHeightPxChanged(h)
    }
    DisposableEffect(Unit) { onDispose { hideIme(imeViewRef, imeCtrl); onHeightPxChanged(0f) } }

    fun toggleMod(cur: ModLevel): ModLevel = if (cur == ModLevel.OFF) ModLevel.ONE_SHOT else ModLevel.OFF
    fun lockHaptic() = haptics.performHapticFeedback(HapticFeedbackType.LongPress)

    Column(
        modifier = modifier.fillMaxWidth()
            .onGloballyPositioned { totalDockHeightPx = it.size.height.toFloat() }
            .background(DOCK_BG)
            .windowInsetsPadding(WindowInsets.ime.union(WindowInsets.navigationBars))
            .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null) {}
    ) {
        AndroidView(
            factory = { ctx ->
                ImeBridgeView(ctx).apply {
                    onCommitText = { curCommit(it) }; onDeleteBack = { curDelete(it) }; onHardwareKey = { curHwKey(it) }
                    imeViewRef = this
                }
            },
            update = { view ->
                view.onCommitText = { curCommit(it) }; view.onDeleteBack = { curDelete(it) }; view.onHardwareKey = { curHwKey(it) }
                imeViewRef = view
            },
            modifier = Modifier.size(1.dp)
        )
        HorizontalDivider(thickness = 0.75.dp, color = DOCK_BORDER)

        Row(
            modifier = Modifier.fillMaxWidth().onGloballyPositioned { barHeightPx = it.size.height.toFloat() }
                .horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically
        ) {
            BarModKey(icon = RdKeyboardIcons.WinLogo, desc = "Windows key", level = mods.win,
                onLong = { lockHaptic(); mods = mods.copy(win = ModLevel.LOCKED) }) {
                if (mods.win == ModLevel.ONE_SHOT) dispatchKey("win") else mods = mods.copy(win = toggleMod(mods.win))
            }
            BarModKey("Shift", level = mods.shift, onLong = { lockHaptic(); mods = mods.copy(shift = ModLevel.LOCKED) }) {
                mods = mods.copy(shift = toggleMod(mods.shift))
            }
            BarModKey("Ctrl", level = mods.ctrl, onLong = { lockHaptic(); mods = mods.copy(ctrl = ModLevel.LOCKED) }) {
                mods = mods.copy(ctrl = toggleMod(mods.ctrl))
            }
            BarModKey("Alt", level = mods.alt, onLong = { lockHaptic(); mods = mods.copy(alt = ModLevel.LOCKED) }) {
                mods = mods.copy(alt = toggleMod(mods.alt))
            }
            BarModKey("AltGr", level = mods.altGr, onLong = { lockHaptic(); mods = mods.copy(altGr = ModLevel.LOCKED) }) {
                mods = mods.copy(altGr = toggleMod(mods.altGr))
            }
            BarActionKey("Del", repeatable = true) { dispatchKey("delete") }
            BarActionKey("Esc") { dispatchKey("escape") }
            BarActionKey("Tab") { dispatchKey("tab") }
            BarModeToggleKey(extendedKeypadOpen = extendedKeypadOpen) {
                imeWasVisible = false; imeArmReady = false
                if (!extendedKeypadOpen) {
                    extendedKeypadOpen = true
                    hideIme(imeViewRef, imeCtrl)
                } else {
                    extendedKeypadOpen = false
                }
            }
            BarActionKey("Paste") { onPasteOrCtrlV() }
            BarActionKey(icon = RdKeyboardIcons.KeyboardHide, desc = "Hide keyboard") {
                imeWasVisible = false; imeArmReady = false; hideIme(imeViewRef, imeCtrl); onClose()
            }
        }

        AnimatedVisibility(visible = extendedKeypadOpen) {
            RdExtendedKeypad(
                numpadMode = numpadMode,
                onToggleNumpad = { numpadMode = !numpadMode },
                onKey = { dispatchKey(it) },
                onRightClickAtCursor = onRightClickAtCursor,
                onPasteOrCtrlV = onPasteOrCtrlV
            )
        }
    }
}

private class ImeBridgeView(context: Context) : View(context) {
    var onCommitText: ((String) -> Unit)? = null
    var onDeleteBack: ((Int) -> Unit)? = null
    var onHardwareKey: ((String) -> Unit)? = null

    init {
        isFocusable = true; isFocusableInTouchMode = true
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    override fun onCheckIsTextEditor(): Boolean = true

    override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection {
        outAttrs.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        outAttrs.imeOptions = EditorInfo.IME_ACTION_NONE or EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_FULLSCREEN
        return object : BaseInputConnection(this, false) {
            override fun commitText(text: CharSequence?, newCursorPosition: Int): Boolean {
                val str = text?.toString().orEmpty()
                if (str.isNotEmpty()) onCommitText?.invoke(str)
                return true
            }
            override fun deleteSurroundingText(beforeLength: Int, afterLength: Int): Boolean {
                if (beforeLength > 0) onDeleteBack?.invoke(beforeLength); return true
            }
            override fun deleteSurroundingTextInCodePoints(beforeLength: Int, afterLength: Int): Boolean {
                if (beforeLength > 0) onDeleteBack?.invoke(beforeLength); return true
            }
            override fun performEditorAction(editorAction: Int): Boolean { onHardwareKey?.invoke("enter"); return true }
            override fun sendKeyEvent(event: KeyEvent): Boolean =
                if (dispatchBridgeKey(event)) true else super.sendKeyEvent(event)
        }
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean =
        if (dispatchBridgeKey(event)) true else super.onKeyDown(keyCode, event)

    private fun dispatchBridgeKey(event: KeyEvent): Boolean {
        val mapped = mapSpecialKeyCode(event.keyCode)
        if (mapped != null) { if (event.action == KeyEvent.ACTION_DOWN) onHardwareKey?.invoke(mapped); return true }
        if (event.action == KeyEvent.ACTION_DOWN) {
            val ch = event.unicodeChar.takeIf { it != 0 && !Character.isISOControl(it) }
                ?: if (event.isCtrlPressed || event.isAltPressed || event.isMetaPressed) {
                    event.getUnicodeChar(0).takeIf { it != 0 && !Character.isISOControl(it) }
                } else null
            if (ch != null) { onCommitText?.invoke(String(Character.toChars(ch))); return true }
        }
        return false
    }
}

private fun mapSpecialKeyCode(keyCode: Int): String? = when (keyCode) {
    KeyEvent.KEYCODE_DEL -> "backspace"
    KeyEvent.KEYCODE_FORWARD_DEL -> "delete"
    KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER -> "enter"
    KeyEvent.KEYCODE_TAB -> "tab"
    KeyEvent.KEYCODE_ESCAPE -> "escape"
    KeyEvent.KEYCODE_DPAD_UP -> "up"
    KeyEvent.KEYCODE_DPAD_DOWN -> "down"
    KeyEvent.KEYCODE_DPAD_LEFT -> "left"
    KeyEvent.KEYCODE_DPAD_RIGHT -> "right"
    KeyEvent.KEYCODE_MOVE_HOME -> "home"
    KeyEvent.KEYCODE_MOVE_END -> "end"
    KeyEvent.KEYCODE_PAGE_UP -> "pgup"
    KeyEvent.KEYCODE_PAGE_DOWN -> "pgdn"
    KeyEvent.KEYCODE_INSERT -> "insert"
    else -> null
}

private fun requestShowIme(view: ImeBridgeView?, imeCtrl: SoftwareKeyboardController?) {
    val v = view ?: run { imeCtrl?.show(); return }
    v.requestFocus()
    val imm = v.context.getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager
    if (v.windowToken != null) { imm?.showSoftInput(v, InputMethodManager.SHOW_IMPLICIT); imeCtrl?.show() }
    else v.post { v.requestFocus(); imm?.showSoftInput(v, InputMethodManager.SHOW_IMPLICIT); imeCtrl?.show() }
}

private fun hideIme(view: ImeBridgeView?, imeCtrl: SoftwareKeyboardController?) {
    imeCtrl?.hide()
    val v = view ?: return
    val imm = v.context.getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager
    v.windowToken?.let { imm?.hideSoftInputFromWindow(it, 0) }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun BarModKey(
    label: String? = null,
    icon: ImageVector? = null,
    desc: String = "",
    level: ModLevel,
    onLong: () -> Unit,
    onTap: () -> Unit
) {
    val locked = level == ModLevel.LOCKED
    val oneShot = level == ModLevel.ONE_SHOT
    val bg = when { locked -> BAR_COBALT; oneShot -> BAR_ONESHOT_BG; else -> BAR_KEY_BG }
    val border = when { locked -> Color(0xFF60A5FA); oneShot -> BAR_COBALT; else -> BAR_KEY_BORDER }
    val shape = RoundedCornerShape(9.dp)

    Box(
        modifier = Modifier.defaultMinSize(minWidth = 58.dp).height(46.dp).clip(shape)
            .background(bg).border(1.dp, border, shape)
            .combinedClickable(onClick = onTap, onLongClick = onLong)
            .padding(horizontal = 10.dp),
        contentAlignment = Alignment.Center
    ) {
        if (icon != null) Icon(icon, desc, tint = BAR_INK, modifier = Modifier.size(16.dp))
        else if (label != null) Text(label, color = BAR_INK, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, softWrap = false, overflow = TextOverflow.Clip)
        if (oneShot || locked) {
            Box(Modifier.align(Alignment.TopEnd).padding(4.dp).size(4.dp).clip(CircleShape).background(if (locked) Color.White else Color(0xFF60A5FA)))
        }
    }
}

@Composable
private fun BarActionKey(
    label: String? = null,
    icon: ImageVector? = null,
    desc: String = "",
    repeatable: Boolean = false,
    onClick: () -> Unit
) {
    val scope = rememberCoroutineScope()
    val curClick by rememberUpdatedState(onClick)
    var pressed by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(9.dp)
    val touchMod = if (repeatable) {
        Modifier.pointerInput(Unit) {
            awaitEachGesture {
                awaitFirstDown(requireUnconsumed = false); pressed = true; var repeated = false
                val job: Job = scope.launch { delay(340L); repeated = true; while (true) { curClick(); delay(65L) } }
                val up = waitForUpOrCancellation(); job.cancel(); pressed = false
                if (up != null && !repeated) curClick()
            }
        }
    } else Modifier.clickable(onClick = onClick)

    Box(
        modifier = Modifier.defaultMinSize(minWidth = 58.dp).height(46.dp).clip(shape)
            .background(if (pressed) BAR_KEY_PRESSED else BAR_KEY_BG).border(1.dp, BAR_KEY_BORDER, shape)
            .then(touchMod).padding(horizontal = 10.dp),
        contentAlignment = Alignment.Center
    ) {
        if (icon != null) Icon(icon, desc, tint = BAR_INK, modifier = Modifier.size(18.dp))
        else if (label != null) Text(label, color = BAR_INK, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, softWrap = false)
    }
}

@Composable
private fun BarModeToggleKey(extendedKeypadOpen: Boolean, onClick: () -> Unit) {
    val shape = RoundedCornerShape(9.dp)
    val bg = if (extendedKeypadOpen) BAR_COBALT else BAR_KEY_BG
    val border = if (extendedKeypadOpen) Color(0xFF60A5FA) else BAR_KEY_BORDER
    Row(
        modifier = Modifier.defaultMinSize(minWidth = 60.dp).height(46.dp).clip(shape)
            .background(bg).border(1.dp, border, shape).clickable(onClick = onClick).padding(horizontal = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(5.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        if (!extendedKeypadOpen) {
            Icon(RdKeyboardIcons.KeypadGrid, "PC keypad", tint = BAR_INK, modifier = Modifier.size(15.dp))
            Text("Fn", color = BAR_INK, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, softWrap = false)
        } else {
            Text("ABC", color = BAR_INK, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, softWrap = false)
        }
    }
}
