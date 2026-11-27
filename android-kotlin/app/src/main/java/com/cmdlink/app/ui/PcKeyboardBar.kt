package com.cmdlink.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.unit.dp
import com.cmdlink.app.rd.RdKeyboardIcons

private enum class KeyboardDrawer { NONE, FN, EXTRA }

@Composable
fun PcKeyboardBar(
    mods: ModifierState,
    onModsChange: (ModifierState) -> Unit,
    onKey: (key: String, ctrl: Boolean, alt: Boolean, shift: Boolean, win: Boolean) -> Unit,
    onPasteOrCtrlV: () -> Unit
) {
    val wb = LocalWorkbench.current
    val haptics = LocalHapticFeedback.current
    var drawer by remember { mutableStateOf(KeyboardDrawer.NONE) }
    val curMods by rememberUpdatedState(mods)
    val curOnKey by rememberUpdatedState(onKey)
    val curOnModsChange by rememberUpdatedState(onModsChange)
    val curOnPasteOrCtrlV by rememberUpdatedState(onPasteOrCtrlV)

    fun fireKey(key: String) {
        val m = curMods
        curOnKey(key, m.ctrlActive, m.altActive, m.shiftActive, m.winActive)
        if (m.hasAny) {
            val next = m.clearOneShots()
            if (next != m) curOnModsChange(next)
        }
    }

    fun updateMod(
        next: ModLevel,
        apply: (ModifierState, ModLevel) -> ModifierState
    ) {
        curOnModsChange(apply(curMods, next))
    }

    fun toggleLevel(cur: ModLevel): ModLevel =
        if (cur == ModLevel.OFF) (if (curMods.pinned) ModLevel.LOCKED else ModLevel.ONE_SHOT) else ModLevel.OFF

    val curFireKey by rememberUpdatedState(::fireKey)

    Column(modifier = Modifier.fillMaxWidth().background(wb.surface)) {
        HorizontalDivider(thickness = 0.5.dp, color = wb.border.copy(alpha = 0.6f))

        if (drawer == KeyboardDrawer.FN) {
            Column(
                modifier = Modifier.fillMaxWidth().background(wb.canvas).padding(horizontal = 8.dp, vertical = 4.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp)
            ) {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    (1..6).forEach { n -> ActionKey("F$n", Modifier.weight(1f)) { curFireKey("f$n") } }
                }
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    (7..12).forEach { n -> ActionKey("F$n", Modifier.weight(1f)) { curFireKey("f$n") } }
                }
            }
            HorizontalDivider(thickness = 0.5.dp, color = wb.border.copy(alpha = 0.6f))
        }

        if (drawer == KeyboardDrawer.EXTRA) {
            Column(
                modifier = Modifier.fillMaxWidth().background(wb.canvas).padding(horizontal = 8.dp, vertical = 4.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp)
            ) {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    ActionKey("Esc", Modifier.weight(1f)) { curFireKey("esc") }
                    ActionKey("Tab", Modifier.weight(1f), repeatable = true) { curFireKey("tab") }
                    ActionKey("Home", Modifier.weight(1.1f)) { curFireKey("home") }
                    ActionKey("End", Modifier.weight(1f)) { curFireKey("end") }
                    ActionKey("Ins", Modifier.weight(0.95f)) { curFireKey("ins") }
                    ActionKey("Del", Modifier.weight(0.95f), repeatable = true) { curFireKey("del") }
                    ActionKey("PgUp", Modifier.weight(1.1f), repeatable = true) { curFireKey("pgup") }
                    ActionKey("PgDn", Modifier.weight(1.1f), repeatable = true) { curFireKey("pgdn") }
                }
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    ActionKey("PrtScr", Modifier.weight(1.1f)) { curFireKey("prtscr") }
                    ActionKey("ScrLk", Modifier.weight(1.05f)) { curFireKey("scrolllock") }
                    ActionKey("Pause", Modifier.weight(1f)) { curFireKey("pause") }
                    ActionKey("Menu", Modifier.weight(1f)) { curFireKey("menu") }
                    ActionKey("Enter", Modifier.weight(1.15f), accent = true, repeatable = false) { curFireKey("enter") }
                }
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    ActionKey("<", Modifier.weight(0.85f), repeatable = true) { curFireKey("left") }
                    ActionKey("^", Modifier.weight(0.85f), repeatable = true) { curFireKey("up") }
                    ActionKey("v", Modifier.weight(0.85f), repeatable = true) { curFireKey("down") }
                    ActionKey(">", Modifier.weight(0.85f), repeatable = true) { curFireKey("right") }
                    ActionKey("Ctrl+C", Modifier.weight(1.25f), danger = true) { curOnKey("c", true, false, false, false) }
                    ActionKey("Ctrl+V", Modifier.weight(1.25f)) { curOnPasteOrCtrlV() }
                    ActionKey("Ctrl+S", Modifier.weight(1.25f)) { curOnKey("s", true, false, false, false) }
                }
            }
            HorizontalDivider(thickness = 0.5.dp, color = wb.border.copy(alpha = 0.6f))
        }

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(40.dp)
                .padding(horizontal = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalAlignment = Alignment.CenterVertically
        ) {
            HoldableModKey(
                label = "Ctrl", level = mods.ctrl, globalPin = mods.pinned,
                onTap = { updateMod(toggleLevel(curMods.ctrl)) { s, l -> s.copy(ctrl = l) } },
                onLongHoldLock = {
                    haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                    updateMod(ModLevel.LOCKED) { s, l -> s.copy(ctrl = l) }
                },
                modifier = Modifier.weight(1f)
            )
            HoldableModKey(
                label = "Alt", level = mods.alt, globalPin = mods.pinned,
                onTap = { updateMod(toggleLevel(curMods.alt)) { s, l -> s.copy(alt = l) } },
                onLongHoldLock = {
                    haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                    updateMod(ModLevel.LOCKED) { s, l -> s.copy(alt = l) }
                },
                modifier = Modifier.weight(0.92f)
            )
            HoldableModKey(
                label = "Shift", level = mods.shift, globalPin = mods.pinned,
                onTap = { updateMod(toggleLevel(curMods.shift)) { s, l -> s.copy(shift = l) } },
                onLongHoldLock = {
                    haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                    updateMod(ModLevel.LOCKED) { s, l -> s.copy(shift = l) }
                },
                modifier = Modifier.weight(1.1f)
            )
            HoldableModKey(
                label = "Win", level = mods.win, globalPin = mods.pinned,
                onTap = {
                    if (curMods.win == ModLevel.ONE_SHOT) {
                        curOnKey("win", false, false, false, true)
                        updateMod(ModLevel.OFF) { s, l -> s.copy(win = l) }
                    } else {
                        updateMod(toggleLevel(curMods.win)) { s, l -> s.copy(win = l) }
                    }
                },
                onLongHoldLock = {
                    haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                    updateMod(ModLevel.LOCKED) { s, l -> s.copy(win = l) }
                },
                modifier = Modifier.weight(0.95f)
            )
            DrawerToggleKey(
                label = "Fn",
                active = drawer == KeyboardDrawer.FN,
                onClick = { drawer = if (drawer == KeyboardDrawer.FN) KeyboardDrawer.NONE else KeyboardDrawer.FN },
                modifier = Modifier.weight(0.84f)
            )
            Box(
                modifier = Modifier
                    .weight(0.8f)
                    .height(33.dp)
                    .clip(RoundedCornerShape(8.dp))
                    .background(if (mods.pinned) wb.accent else wb.keyCapBg)
                    .clickable {
                        val m = curMods
                        val nextPin = !m.pinned
                        curOnModsChange(
                            m.copy(
                                pinned = nextPin,
                                ctrl = if (!nextPin && m.ctrl == ModLevel.LOCKED) ModLevel.OFF else m.ctrl,
                                alt = if (!nextPin && m.alt == ModLevel.LOCKED) ModLevel.OFF else m.alt,
                                altGr = if (!nextPin && m.altGr == ModLevel.LOCKED) ModLevel.OFF else m.altGr,
                                shift = if (!nextPin && m.shift == ModLevel.LOCKED) ModLevel.OFF else m.shift,
                                win = if (!nextPin && m.win == ModLevel.LOCKED) ModLevel.OFF else m.win
                            )
                        )
                    },
                contentAlignment = Alignment.Center
            ) {
                Icon(
                    imageVector = CmdIcons.Pin,
                    contentDescription = if (mods.pinned) "Unpin held modifiers" else "Pin held modifiers",
                    tint = if (mods.pinned) wb.onAccent else wb.inkPrimary,
                    modifier = Modifier.size(16.dp)
                )
            }
            Box(
                modifier = Modifier
                    .weight(0.95f)
                    .height(33.dp)
                    .clip(RoundedCornerShape(8.dp))
                    .background(wb.accent)
                    .clickable { curFireKey("enter") },
                contentAlignment = Alignment.Center
            ) {
                Icon(
                    imageVector = RdKeyboardIcons.ReturnKey,
                    contentDescription = "Enter",
                    tint = wb.onAccent,
                    modifier = Modifier.size(16.dp)
                )
            }
            DrawerToggleKey(
                label = "...",
                active = drawer == KeyboardDrawer.EXTRA,
                onClick = { drawer = if (drawer == KeyboardDrawer.EXTRA) KeyboardDrawer.NONE else KeyboardDrawer.EXTRA },
                modifier = Modifier.weight(0.84f)
            )
        }
    }
}
