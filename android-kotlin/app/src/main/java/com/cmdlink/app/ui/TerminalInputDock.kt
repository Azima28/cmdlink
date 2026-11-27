package com.cmdlink.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun TerminalInputDock(
    directKeyMode: Boolean,
    mods: ModifierState,
    onModsChange: (ModifierState) -> Unit,
    onToggleDirectKey: () -> Unit,
    onSendCommandLine: (String) -> Unit,
    onSendPastedText: (rawText: String, submitWithEnter: Boolean) -> Unit,
    onSendRaw: (String) -> Unit,
    onSendKey: (key: String, ctrl: Boolean, alt: Boolean, shift: Boolean, win: Boolean) -> Unit
) {
    val wb = LocalWorkbench.current
    val maxLines = 2

    var commandValue by remember { mutableStateOf(TextFieldValue("")) }
    var liveValue by remember { mutableStateOf(TextFieldValue("")) }

    val activeModBadge = mods.badgePrefix()
    val currentValue = if (directKeyMode) liveValue else commandValue
    val activeText = currentValue.text
    val lineCount = if (activeText.isEmpty()) 0 else activeText.count { it == '\n' } + 1
    val showLengthBar = activeText.contains('\n') || activeText.length > 80

    fun dispatchSendButton() {
        if (directKeyMode) {
            if (mods.hasAny) {
                onSendKey("enter", mods.ctrlActive, mods.altActive, mods.shiftActive, mods.winActive)
                onModsChange(mods.clearOneShots())
            } else {
                onSendRaw("\r")
            }
            liveValue = TextFieldValue("")
        } else {
            val txt = commandValue.text
            if (mods.hasAny && txt.isEmpty()) {
                onSendKey("enter", mods.ctrlActive, mods.altActive, mods.shiftActive, mods.winActive)
                onModsChange(mods.clearOneShots())
            } else if (txt.contains('\n') || txt.length > 80) {
                onSendPastedText(txt, true)
                commandValue = TextFieldValue("")
            } else {
                onSendCommandLine(txt)
                commandValue = TextFieldValue("")
            }
        }
    }

    fun handleLiveChange(updated: TextFieldValue) {
        val delta = diffText(liveValue.text, updated.text)
        val isSingleTyped = mods.hasAny && delta.deletedCount == 0 &&
            delta.inserted.length == 1 && delta.inserted != "\n" &&
            updated.text.length == liveValue.text.length + 1
        if (isSingleTyped) {
            onSendKey(delta.inserted, mods.ctrlActive, mods.altActive, mods.shiftActive, mods.winActive)
            onModsChange(mods.clearOneShots())
            return
        }
        if (delta.deletedCount > 0) {
            if (mods.hasAny && delta.inserted.isEmpty()) {
                onSendKey("backspace", mods.ctrlActive, mods.altActive, mods.shiftActive, mods.winActive)
                onModsChange(mods.clearOneShots())
            } else {
                repeat(delta.deletedCount) { onSendRaw("\u0008") }
            }
        }
        if (delta.inserted.isNotEmpty()) {
            if (delta.inserted == "\n") {
                if (mods.hasAny) {
                    onSendKey("enter", mods.ctrlActive, mods.altActive, mods.shiftActive, mods.winActive)
                    onModsChange(mods.clearOneShots())
                } else {
                    onSendRaw("\r")
                }
            } else if (delta.inserted.length > 1 || delta.inserted.contains('\n')) {
                onSendPastedText(delta.inserted, false)
                if (mods.hasAny) onModsChange(mods.clearOneShots())
            } else {
                onSendRaw(delta.inserted)
            }
        }
        liveValue = if (updated.composition == null && updated.text.length > 512 && delta.inserted.length <= 1) {
            val tail = updated.text.takeLast(128)
            TextFieldValue(tail, TextRange(tail.length))
        } else {
            updated
        }
    }

    fun handleCommandChange(updated: TextFieldValue) {
        val delta = diffText(commandValue.text, updated.text)
        val isSingleTyped = mods.hasAny && delta.deletedCount == 0 &&
            delta.inserted.length == 1 && delta.inserted != "\n" &&
            updated.text.length == commandValue.text.length + 1
        if (isSingleTyped) {
            onSendKey(delta.inserted, mods.ctrlActive, mods.altActive, mods.shiftActive, mods.winActive)
            onModsChange(mods.clearOneShots())
        } else if (
            delta.deletedCount == 0 &&
            delta.inserted == "\n" &&
            updated.text.length == commandValue.text.length + 1 &&
            !commandValue.text.contains('\n')
        ) {
            dispatchSendButton()
        } else {
            commandValue = updated
        }
    }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(wb.surface)
            .padding(horizontal = 10.dp, vertical = 4.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp)
    ) {
        if (showLengthBar) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(10.dp))
                    .background(wb.surfaceAlt)
                    .padding(start = 12.dp, end = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween
            ) {
                val summary = if (lineCount > 1) "$lineCount lines  ${activeText.length} chars" else "${activeText.length} chars"
                Text(summary, color = wb.inkSecondary, fontFamily = FontFamily.Monospace, fontSize = 11.sp)
                Row(
                    modifier = Modifier
                        .heightIn(min = 40.dp)
                        .clip(RoundedCornerShape(8.dp))
                        .clickable {
                            if (directKeyMode) liveValue = TextFieldValue("")
                            else commandValue = TextFieldValue("")
                        }
                        .padding(horizontal = 10.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Icon(CmdIcons.Close, "Clear input", tint = wb.inkSecondary, modifier = Modifier.size(14.dp))
                    Spacer(Modifier.width(4.dp))
                    Text("Clear", color = wb.inkPrimary, fontSize = 12.sp, fontWeight = FontWeight.Medium)
                }
            }
        }

        Row(
            modifier = Modifier.fillMaxWidth().heightIn(min = 40.dp),
            verticalAlignment = Alignment.Bottom,
            horizontalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            Box(
                modifier = Modifier
                    .height(40.dp)
                    .clip(RoundedCornerShape(20.dp))
                    .background(if (directKeyMode) wb.accent else wb.surfaceAlt)
                    .clickable(onClick = onToggleDirectKey)
                    .padding(horizontal = 12.dp),
                contentAlignment = Alignment.Center
            ) {
                Text(
                    text = if (directKeyMode) "Live" else "Draft",
                    color = if (directKeyMode) wb.onAccent else wb.inkPrimary,
                    fontFamily = FontFamily.Monospace,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold
                )
            }

            val inputBorderMod = if (mods.hasAny || directKeyMode) {
                Modifier.border(1.dp, wb.accent.copy(alpha = 0.65f), RoundedCornerShape(20.dp))
            } else {
                Modifier
            }
            Box(
                modifier = Modifier
                    .weight(1f)
                    .heightIn(min = 40.dp)
                    .clip(RoundedCornerShape(20.dp))
                    .background(wb.terminalBg)
                    .then(inputBorderMod)
                    .padding(horizontal = 14.dp, vertical = 10.dp),
                contentAlignment = Alignment.CenterStart
            ) {
                BasicTextField(
                    value = currentValue,
                    onValueChange = { if (directKeyMode) handleLiveChange(it) else handleCommandChange(it) },
                    singleLine = false,
                    minLines = 1,
                    maxLines = maxLines,
                    textStyle = TextStyle(color = wb.inkPrimary, fontFamily = FontFamily.Monospace, fontSize = 14.sp, lineHeight = 19.sp),
                    cursorBrush = SolidColor(wb.accent),
                    keyboardOptions = KeyboardOptions(
                        autoCorrectEnabled = false,
                        keyboardType = KeyboardType.Text,
                        imeAction = ImeAction.Send
                    ),
                    keyboardActions = KeyboardActions(onSend = { dispatchSendButton() }),
                    modifier = Modifier.fillMaxWidth(),
                    decorationBox = { inner ->
                        if (activeText.isEmpty()) {
                            val hint = when {
                                activeModBadge.isNotEmpty() -> "${activeModBadge}press any key..."
                                directKeyMode -> "Live typing..."
                                else -> "Type command..."
                            }
                            Text(
                                text = hint,
                                color = if (activeModBadge.isNotEmpty()) wb.accentText else wb.inkSecondary,
                                fontFamily = FontFamily.Monospace,
                                fontSize = 13.sp,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis
                            )
                        }
                        inner()
                    }
                )
            }

            Box(
                modifier = Modifier
                    .size(40.dp)
                    .clip(CircleShape)
                    .background(wb.accent)
                    .clickable { dispatchSendButton() },
                contentAlignment = Alignment.Center
            ) {
                Icon(CmdIcons.Send, "Send command", tint = wb.onAccent, modifier = Modifier.size(18.dp))
            }
        }
    }
}
