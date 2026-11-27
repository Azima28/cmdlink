package com.cmdlink.app.ui

enum class ModLevel {
    OFF,
    ONE_SHOT,
    LOCKED
}

data class ModifierState(
    val ctrl: ModLevel = ModLevel.OFF,
    val alt: ModLevel = ModLevel.OFF,
    val altGr: ModLevel = ModLevel.OFF,
    val shift: ModLevel = ModLevel.OFF,
    val win: ModLevel = ModLevel.OFF,
    val pinned: Boolean = false
) {
    val ctrlActive: Boolean get() = ctrl != ModLevel.OFF
    val altActive: Boolean get() = alt != ModLevel.OFF
    val altGrActive: Boolean get() = altGr != ModLevel.OFF
    val shiftActive: Boolean get() = shift != ModLevel.OFF
    val winActive: Boolean get() = win != ModLevel.OFF
    val hasAny: Boolean get() = ctrlActive || altActive || altGrActive || shiftActive || winActive

    fun clearOneShots(): ModifierState {
        if (pinned) return this
        return copy(
            ctrl = if (ctrl == ModLevel.ONE_SHOT) ModLevel.OFF else ctrl,
            alt = if (alt == ModLevel.ONE_SHOT) ModLevel.OFF else alt,
            altGr = if (altGr == ModLevel.ONE_SHOT) ModLevel.OFF else altGr,
            shift = if (shift == ModLevel.ONE_SHOT) ModLevel.OFF else shift,
            win = if (win == ModLevel.ONE_SHOT) ModLevel.OFF else win
        )
    }

    fun badgePrefix(): String = buildString {
        if (ctrlActive) append(if (ctrl == ModLevel.LOCKED || pinned) "CTRL+" else "Ctrl+")
        if (altActive) append(if (alt == ModLevel.LOCKED || pinned) "ALT+" else "Alt+")
        if (altGrActive) append(if (altGr == ModLevel.LOCKED || pinned) "ALTGR+" else "AltGr+")
        if (shiftActive) append(if (shift == ModLevel.LOCKED || pinned) "SHIFT+" else "Shift+")
        if (winActive) append(if (win == ModLevel.LOCKED || pinned) "WIN+" else "Win+")
    }
}

internal data class TextDelta(
    val deletedCount: Int,
    val inserted: String
)

internal fun diffText(prev: String, next: String): TextDelta {
    var prefix = 0
    val minLen = minOf(prev.length, next.length)
    while (prefix < minLen && prev[prefix] == next[prefix]) {
        prefix++
    }
    var suffix = 0
    while (
        suffix < (prev.length - prefix) &&
        suffix < (next.length - prefix) &&
        prev[prev.length - 1 - suffix] == next[next.length - 1 - suffix]
    ) {
        suffix++
    }
    val deleted = (prev.length - prefix - suffix).coerceAtLeast(0)
    val added = next.substring(prefix, (next.length - suffix).coerceAtLeast(prefix))
    return TextDelta(deleted, added)
}
