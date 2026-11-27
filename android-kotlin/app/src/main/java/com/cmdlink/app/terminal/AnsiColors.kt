package com.cmdlink.app.terminal

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration

data class CellStyle(
    val fg: Color? = null,
    val bg: Color? = null,
    val bold: Boolean = false,
    val dim: Boolean = false,
    val underline: Boolean = false,
    val inverse: Boolean = false
) {
    fun toSpanStyle(isDark: Boolean): SpanStyle? {
        if (fg == null && bg == null && !bold && !dim && !underline && !inverse) return null
        val defaultFg = if (isDark) Color(0xFFE8EDF5) else Color(0xFF111827)
        val defaultBg = if (isDark) Color(0xFF07090D) else Color(0xFFFFFFFF)
        val effFg = if (inverse) (bg ?: defaultBg) else fg
        val effBg = if (inverse) (fg ?: defaultFg) else bg
        val finalFg = when {
            effFg != null && dim -> effFg.copy(alpha = 0.68f)
            effFg != null -> effFg
            dim -> defaultFg.copy(alpha = 0.62f)
            else -> Color.Unspecified
        }
        return SpanStyle(
            color = finalFg,
            background = effBg ?: Color.Unspecified,
            fontWeight = if (bold) FontWeight.Bold else null,
            textDecoration = if (underline) TextDecoration.Underline else null
        )
    }
}

object AnsiPalette {
    val DARK_16 = arrayOf(
        Color(0xFF6B7C93), Color(0xFFF87171), Color(0xFF4ADE80), Color(0xFFFBBF24),
        Color(0xFF60A5FA), Color(0xFFC084FC), Color(0xFF22D3EE), Color(0xFFE2E8F0),
        Color(0xFF94A3B8), Color(0xFFFCA5A5), Color(0xFF86EFAC), Color(0xFFFDE047),
        Color(0xFF93C5FD), Color(0xFFD8B4FE), Color(0xFF67E8F9), Color(0xFFFFFFFF)
    )

    val LIGHT_16 = arrayOf(
        Color(0xFF1E293B), Color(0xFFB91C1C), Color(0xFF15803D), Color(0xFFA16207),
        Color(0xFF1D4ED8), Color(0xFF7E22CE), Color(0xFF0E7490), Color(0xFF334155),
        Color(0xFF475569), Color(0xFFDC2626), Color(0xFF16A34A), Color(0xFFB45309),
        Color(0xFF2563EB), Color(0xFF9333EA), Color(0xFF0891B2), Color(0xFF0F172A)
    )

    fun applySgr(cur: CellStyle, paramStr: String, isDark: Boolean): CellStyle {
        if (paramStr.isEmpty()) return DEFAULT_CELL_STYLE
        val palette = if (isDark) DARK_16 else LIGHT_16
        val codes = paramStr.split(';').map { it.toIntOrNull() ?: 0 }
        var st = cur
        var idx = 0
        while (idx < codes.size) {
            when (val code = codes[idx]) {
                0 -> st = DEFAULT_CELL_STYLE
                1 -> st = st.copy(bold = true)
                2 -> st = st.copy(dim = true)
                4 -> st = st.copy(underline = true)
                7 -> st = st.copy(inverse = true)
                22 -> st = st.copy(bold = false, dim = false)
                24 -> st = st.copy(underline = false)
                27 -> st = st.copy(inverse = false)
                in 30..37 -> st = st.copy(fg = palette[code - 30])
                39 -> st = st.copy(fg = null)
                in 40..47 -> st = st.copy(bg = palette[code - 40].copy(alpha = 0.28f))
                49 -> st = st.copy(bg = null)
                in 90..97 -> st = st.copy(fg = palette[code - 90 + 8])
                in 100..107 -> st = st.copy(bg = palette[code - 100 + 8].copy(alpha = 0.28f))
                38, 48 -> {
                    val isFg = code == 38
                    if (idx + 2 < codes.size && codes[idx + 1] == 5) {
                        val c = xterm256Color(codes[idx + 2], palette)
                        st = if (isFg) st.copy(fg = c) else st.copy(bg = c.copy(alpha = 0.30f))
                        idx += 2
                    } else if (idx + 4 < codes.size && codes[idx + 1] == 2) {
                        val r = codes[idx + 2].coerceIn(0, 255)
                        val g = codes[idx + 3].coerceIn(0, 255)
                        val b = codes[idx + 4].coerceIn(0, 255)
                        val c = Color(r, g, b)
                        st = if (isFg) st.copy(fg = c) else st.copy(bg = c.copy(alpha = 0.30f))
                        idx += 4
                    }
                }
            }
            idx++
        }
        return st
    }

    private fun xterm256Color(index: Int, palette: Array<Color>): Color {
        if (index in 0..15) return palette[index]
        if (index in 16..231) {
            val n = index - 16
            return Color((n / 36) * 51, ((n / 6) % 6) * 51, (n % 6) * 51)
        }
        if (index in 232..255) {
            val gray = 8 + (index - 232) * 10
            return Color(gray, gray, gray)
        }
        return palette[7]
    }
}
