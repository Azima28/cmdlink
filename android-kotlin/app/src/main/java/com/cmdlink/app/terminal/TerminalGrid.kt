package com.cmdlink.app.terminal

import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString

internal val DEFAULT_CELL_STYLE = CellStyle()
private val EMPTY_CELLS = emptyArray<TermCell>()

@Immutable
data class TerminalLineItem(val id: Long, val text: AnnotatedString)

@Immutable
class TerminalLinesSnapshot(
    val version: Long,
    val lines: List<TerminalLineItem>,
    val prependedDelta: Int = 0,
    val prependSeq: Long = 0L,
    val inAltScreen: Boolean = false
) {
    override fun equals(other: Any?): Boolean =
        this === other || (other is TerminalLinesSnapshot && version == other.version)

    override fun hashCode(): Int = version.hashCode()

    companion object {
        val EMPTY = TerminalLinesSnapshot(0L, emptyList())
    }
}

internal data class TermCell(var ch: Char = ' ', var style: CellStyle = DEFAULT_CELL_STYLE)

internal class ScrollbackLine(val id: Long, val cells: Array<TermCell>) {
    private var cachedDark: Boolean? = null
    private var cachedText: AnnotatedString? = null

    fun rendered(isDark: Boolean): AnnotatedString {
        val existing = cachedText
        if (existing != null && cachedDark == isDark) return existing
        val built = renderRowAnnotated(cells, -1, isDark)
        cachedDark = isDark
        cachedText = built
        return built
    }
}

internal class TerminalGrid(
    var cols: Int = 80,
    var rows: Int = 30,
    private val maxScrollback: Int = 150_000
) {
    var grid: Array<Array<TermCell>> = emptyGrid(rows, cols)
    private var altGrid: Array<Array<TermCell>>? = null
    var inAltScreen: Boolean = false
        private set
    val scrollback = ArrayDeque<ScrollbackLine>(256)
    val screenPrependedLines = ArrayDeque<ScrollbackLine>(256)
    private var nextLineId: Long = 1L
    private var nextPrependId: Long = -1_000_000L
    private var screenEpochBase: Long = -1_000_000_000L
    var preserveHistoryMode: Boolean = false
    var cursorRow = 0; var cursorCol = 0; var savedRow = 0; var savedCol = 0
    var scrollTop = 0; var scrollBottom = rows - 1; var wrapPending = false
    var screenSnapshotMode = false; var screenSnapshotLines: List<String> = emptyList()
    var screenSnapshotStartOffset: Long = 0L
    private var screenCacheDark: Boolean? = null
    private var screenLineCache = HashMap<String, AnnotatedString>()

    val maxHistoryLines: Int get() = maxScrollback

    fun emptyRow(width: Int = cols): Array<TermCell> = Array(width) { TermCell() }
    fun emptyGrid(h: Int, w: Int): Array<Array<TermCell>> = Array(h) { emptyRow(w) }
    fun resetDimensions(newCols: Int, newRows: Int) { cols = newCols.coerceIn(32, 240); rows = newRows.coerceIn(6, 120) }
    fun hasContent(): Boolean = scrollback.isNotEmpty() || screenPrependedLines.isNotEmpty() ||
        screenSnapshotLines.isNotEmpty() || grid.any { r -> r.any { it.ch != ' ' || it.style.bg != null } }

    fun clearScreenPrepended() {
        screenPrependedLines.clear()
        screenEpochBase -= 10_000_000L
    }

    fun clearAll() {
        screenSnapshotMode = false; screenSnapshotLines = emptyList()
        screenSnapshotStartOffset = 0L
        screenPrependedLines.clear()
        screenEpochBase -= 10_000_000L
        screenCacheDark = null; screenLineCache.clear()
        inAltScreen = false; altGrid = null; scrollback.clear()
        grid = emptyGrid(rows, cols)
        cursorRow = 0; cursorCol = 0; savedRow = 0; savedCol = 0
        scrollTop = 0; scrollBottom = rows - 1; wrapPending = false
    }

    fun softResetPreservingHistory() {
        archiveUsedRows()
        inAltScreen = false; altGrid = null
        grid = emptyGrid(rows, cols)
        cursorRow = 0; cursorCol = 0; savedRow = 0; savedCol = 0
        scrollTop = 0; scrollBottom = rows - 1; wrapPending = false
    }

    fun archiveUsedRows() {
        var first = -1
        var last = -1
        for (r in 0 until rows) {
            if (grid[r].any { it.ch != ' ' || it.style.bg != null }) {
                if (first < 0) first = r
                last = r
            }
        }
        if (first >= 0) {
            for (r in first..last) archiveRow(grid[r])
        }
    }

    fun resize(newCols: Int, newRows: Int) {
        val c = newCols.coerceIn(32, 240)
        val r = newRows.coerceIn(6, 120)
        if (c == cols && r == rows) return
        var pushCount = 0
        if (r < rows) {
            val contentBottom = maxOf(cursorRow, lastNonEmptyRow())
            pushCount = (contentBottom - r + 1).coerceIn(0, rows - r)
            if (!inAltScreen) for (y in 0 until pushCount) archiveRow(grid[y])
        }
        val next = emptyGrid(r, c)
        val copyRows = minOf(r, rows - pushCount)
        val copyCols = minOf(c, cols)
        for (y in 0 until copyRows) for (x in 0 until copyCols) next[y][x] = grid[y + pushCount][x]
        grid = next; cols = c; rows = r
        cursorRow = (cursorRow - pushCount).coerceIn(0, rows - 1)
        cursorCol = cursorCol.coerceIn(0, cols - 1)
        savedRow = (savedRow - pushCount).coerceIn(0, rows - 1)
        savedCol = savedCol.coerceIn(0, cols - 1)
        scrollTop = 0; scrollBottom = rows - 1; wrapPending = false
    }

    fun putChar(c: Char, style: CellStyle) {
        if (wrapPending) { cursorCol = 0; lineFeed(); wrapPending = false }
        if (cursorRow in 0 until rows && cursorCol in 0 until cols) {
            val cell = grid[cursorRow][cursorCol]; cell.ch = c; cell.style = style
        }
        if (cursorCol >= cols - 1) wrapPending = true else cursorCol++
    }

    fun lineFeed() {
        wrapPending = false
        if (cursorRow == scrollBottom) scrollUp(1) else if (cursorRow < rows - 1) cursorRow++
    }

    fun reverseIndex() {
        wrapPending = false
        if (cursorRow == scrollTop) scrollDown(1) else if (cursorRow > 0) cursorRow--
    }

    fun scrollUp(count: Int) {
        val n = count.coerceIn(1, (scrollBottom - scrollTop + 1).coerceAtLeast(1))
        repeat(n) {
            if ((!inAltScreen || preserveHistoryMode) && scrollTop == 0) archiveRow(grid[0])
            for (r in scrollTop until scrollBottom) grid[r] = grid[r + 1]
            grid[scrollBottom] = emptyRow(cols)
        }
    }

    fun scrollDown(count: Int) {
        val n = count.coerceIn(1, (scrollBottom - scrollTop + 1).coerceAtLeast(1))
        repeat(n) {
            for (r in scrollBottom downTo scrollTop + 1) grid[r] = grid[r - 1]
            grid[scrollTop] = emptyRow(cols)
        }
    }

    fun archiveRow(row: Array<TermCell>) {
        var end = row.size
        while (end > 0) {
            val c = row[end - 1]
            if (c.ch == ' ' && c.style == DEFAULT_CELL_STYLE) end-- else break
        }
        val trimmed = if (end == 0) EMPTY_CELLS else Array(end) { i ->
            val src = row[i]
            TermCell(src.ch, src.style)
        }
        scrollback.addLast(ScrollbackLine(nextLineId++, trimmed))
        while (scrollback.size > maxScrollback) scrollback.removeFirst()
    }

    fun switchAltScreen(enable: Boolean) {
        if (enable && !inAltScreen) {
            if (preserveHistoryMode) {
                archiveUsedRows()
                grid = emptyGrid(rows, cols)
                inAltScreen = true
            } else {
                altGrid = grid; grid = emptyGrid(rows, cols); inAltScreen = true
            }
            cursorRow = 0; cursorCol = 0; scrollTop = 0; scrollBottom = rows - 1; wrapPending = false
        } else if (!enable && inAltScreen) {
            if (preserveHistoryMode) {
                archiveUsedRows()
                grid = emptyGrid(rows, cols)
                inAltScreen = false
            } else {
                grid = altGrid?.let { fitGrid(it, cols, rows) } ?: emptyGrid(rows, cols)
                altGrid = null; inAltScreen = false
            }
            cursorRow = cursorRow.coerceIn(0, rows - 1); cursorCol = cursorCol.coerceIn(0, cols - 1)
            scrollTop = 0; scrollBottom = rows - 1; wrapPending = false
        }
    }

    fun replaceActiveGridFrom(src: Array<Array<TermCell>>, cRow: Int, cCol: Int) {
        grid = fitGrid(src, cols, rows)
        cursorRow = cRow.coerceIn(0, rows - 1)
        cursorCol = cCol.coerceIn(0, cols - 1)
        scrollTop = 0; scrollBottom = rows - 1; wrapPending = false
    }

    fun eraseDisplay(mode: Int) {
        when (mode) {
            0 -> { eraseLine(0); for (r in cursorRow + 1 until rows) grid[r] = emptyRow(cols) }
            1 -> { for (r in 0 until cursorRow) grid[r] = emptyRow(cols); eraseLine(1) }
            2, 3 -> {
                if (preserveHistoryMode) archiveUsedRows()
                else if (mode == 3 && !inAltScreen) scrollback.clear()
                for (r in 0 until rows) grid[r] = emptyRow(cols)
            }
        }
    }

    fun eraseLine(mode: Int) {
        if (cursorRow !in 0 until rows) return
        val row = grid[cursorRow]
        when (mode) {
            0 -> for (x in cursorCol until cols) row[x] = TermCell()
            1 -> for (x in 0..cursorCol.coerceAtMost(cols - 1)) row[x] = TermCell()
            2 -> grid[cursorRow] = emptyRow(cols)
        }
    }

    fun lastNonEmptyRow(): Int {
        for (r in rows - 1 downTo 0) if (grid[r].any { it.ch != ' ' || it.style.bg != null }) return r
        return 0
    }

    fun prependScrollbackCells(rows: List<Array<TermCell>>): Int {
        val available = (maxScrollback - scrollback.size).coerceAtLeast(0)
        if (available == 0 || rows.isEmpty()) return 0
        val startIdx = (rows.size - available).coerceAtLeast(0)
        var added = 0
        for (i in rows.lastIndex downTo startIdx) {
            val row = rows[i]
            var end = row.size
            while (end > 0) {
                val c = row[end - 1]
                if (c.ch == ' ' && c.style == DEFAULT_CELL_STYLE) end-- else break
            }
            val trimmed = if (end == 0) EMPTY_CELLS else Array(end) { k ->
                val src = row[k]
                TermCell(src.ch, src.style)
            }
            scrollback.addFirst(ScrollbackLine(nextPrependId--, trimmed))
            added++
        }
        return added
    }

    fun prependScreenLines(lines: List<String>, isDark: Boolean): Int {
        val available = (maxScrollback - screenPrependedLines.size).coerceAtLeast(0)
        if (available == 0 || lines.isEmpty()) return 0
        val startIdx = (lines.size - available).coerceAtLeast(0)
        var added = 0
        for (i in lines.lastIndex downTo startIdx) {
            screenPrependedLines.addFirst(ScrollbackLine(nextPrependId--, parseAnsiLineCells(lines[i], isDark)))
            added++
        }
        return added
    }

    fun promoteScreenHeadLines(skipInOld: Int, count: Int, isDark: Boolean): Int {
        if (count <= 0 || screenSnapshotLines.isEmpty()) return 0
        val from = skipInOld.coerceIn(0, screenSnapshotLines.size)
        val to = (from + count).coerceIn(from, screenSnapshotLines.size)
        if (to <= from) return 0
        var added = 0
        for (i in from until to) {
            if (screenPrependedLines.size >= maxScrollback) break
            val lineId = screenEpochBase - (screenSnapshotStartOffset + i)
            screenPrependedLines.addLast(ScrollbackLine(lineId, parseAnsiLineCells(screenSnapshotLines[i], isDark)))
            added++
        }
        return added
    }

    fun renderSnapshot(
        version: Long,
        isDark: Boolean,
        prependedDelta: Int = 0,
        prependSeq: Long = 0L
    ): TerminalLinesSnapshot {
        if (screenSnapshotMode) {
            if (screenCacheDark != isDark) {
                screenLineCache.clear()
                screenCacheDark = isDark
            }
            val nextCache = HashMap<String, AnnotatedString>(screenSnapshotLines.size * 2 + 4)
            val out = ArrayList<TerminalLineItem>(screenPrependedLines.size + screenSnapshotLines.size)
            for (line in screenPrependedLines) {
                out.add(TerminalLineItem(line.id, line.rendered(isDark)))
            }
            for (idx in screenSnapshotLines.indices) {
                val raw = screenSnapshotLines[idx]
                val parsed = nextCache[raw] ?: screenLineCache[raw] ?: parseAnsiSnapshotLine(raw, isDark)
                nextCache[raw] = parsed
                val lineId = screenEpochBase - (screenSnapshotStartOffset + idx)
                out.add(TerminalLineItem(lineId, parsed))
            }
            screenLineCache = nextCache
            return TerminalLinesSnapshot(version, out, prependedDelta, prependSeq)
        }
        val lastRow = maxOf(lastNonEmptyRow(), cursorRow)
        val sbSize = if (inAltScreen) 0 else scrollback.size
        val out = ArrayList<TerminalLineItem>(sbSize + lastRow + 1)
        if (!inAltScreen) {
            for (line in scrollback) out.add(TerminalLineItem(line.id, line.rendered(isDark)))
        }
        for (r in 0..lastRow) {
            out.add(TerminalLineItem(-1L - r, renderRowAnnotated(grid[r], if (r == cursorRow) cursorCol else -1, isDark)))
        }
        return TerminalLinesSnapshot(version, out, prependedDelta, prependSeq, inAltScreen)
    }

    fun plainText(): String {
        if (screenSnapshotMode) {
            if (screenPrependedLines.isEmpty()) return screenSnapshotLines.joinToString("\n") { stripAnsi(it) }
            val sb = StringBuilder()
            for (line in screenPrependedLines) { appendRowPlain(sb, line.cells); sb.append('\n') }
            for (idx in screenSnapshotLines.indices) {
                sb.append(stripAnsi(screenSnapshotLines[idx]))
                if (idx < screenSnapshotLines.lastIndex) sb.append('\n')
            }
            return sb.toString()
        }
        val sb = StringBuilder()
        if (!inAltScreen) for (line in scrollback) { appendRowPlain(sb, line.cells); sb.append('\n') }
        for (r in 0 until rows) { appendRowPlain(sb, grid[r]); if (r < rows - 1) sb.append('\n') }
        return sb.toString().trimEnd()
    }

    private fun fitGrid(src: Array<Array<TermCell>>, targetCols: Int, targetRows: Int): Array<Array<TermCell>> {
        if (src.size == targetRows && (src.isEmpty() || src[0].size == targetCols)) return src
        val out = emptyGrid(targetRows, targetCols)
        for (y in 0 until minOf(src.size, targetRows)) for (x in 0 until minOf(src[y].size, targetCols)) out[y][x] = src[y][x]
        return out
    }
}

internal fun rowPlainText(row: Array<TermCell>): String {
    var end = row.size
    while (end > 0 && row[end - 1].ch == ' ') end--
    return buildString(end) { for (i in 0 until end) append(row[i].ch) }
}

private fun appendRowPlain(sb: StringBuilder, row: Array<TermCell>) {
    var end = row.size
    while (end > 0 && row[end - 1].ch == ' ') end--
    for (i in 0 until end) sb.append(row[i].ch)
}

internal fun renderRowAnnotated(row: Array<TermCell>, cursorX: Int, isDark: Boolean): AnnotatedString {
    var end = row.size
    while (end > 0 && row[end - 1].ch == ' ' && row[end - 1].style.bg == null) end--
    if (cursorX >= end && cursorX < row.size) end = cursorX + 1
    if (end == 0) return AnnotatedString("")
    val cursorBg = if (isDark) Color(0xFFE8A838) else Color(0xFFB4690E)
    val cursorFg = if (isDark) Color(0xFF151005) else Color(0xFFFFFFFF)
    return buildAnnotatedString {
        var i = 0
        while (i < end) {
            if (i == cursorX) { pushStyle(SpanStyle(color = cursorFg, background = cursorBg)); append(row[i].ch); pop(); i++; continue }
            val st = row[i].style; val runStart = i
            while (i < end && i != cursorX && row[i].style == st) i++
            val span = st.toSpanStyle(isDark)
            if (span != null) pushStyle(span)
            for (k in runStart until i) append(row[k].ch)
            if (span != null) pop()
        }
    }
}

private fun parseAnsiSnapshotLine(raw: String, isDark: Boolean): AnnotatedString {
    var st = DEFAULT_CELL_STYLE
    return buildAnnotatedString {
        var i = 0; val n = raw.length; val run = StringBuilder()
        fun flush() {
            if (run.isEmpty()) return
            val span = st.toSpanStyle(isDark)
            if (span != null) { pushStyle(span); append(run.toString()); pop() } else append(run.toString())
            run.setLength(0)
        }
        while (i < n) {
            if (raw[i] == '\u001B' && i + 1 < n && raw[i + 1] == '[') {
                var j = i + 2; while (j < n && raw[j].code !in 0x40..0x7E) j++
                if (j < n && raw[j] == 'm') { flush(); st = AnsiPalette.applySgr(st, raw.substring(i + 2, j), isDark); i = j + 1; continue }
                else if (j < n) { i = j + 1; continue }
            }
            run.append(raw[i]); i++
        }
        flush()
    }
}

private fun stripAnsi(line: String): String {
    val sb = StringBuilder(line.length); var i = 0
    while (i < line.length) {
        if (line[i] == '\u001B' && i + 1 < line.length && line[i + 1] == '[') {
            i += 2; while (i < line.length && line[i].code !in 0x40..0x7E) i++; if (i < line.length) i++
        } else { sb.append(line[i]); i++ }
    }
    return sb.toString()
}

private fun parseAnsiLineCells(raw: String, isDark: Boolean): Array<TermCell> {
    val clean = raw.trimEnd('\r')
    val cells = ArrayList<TermCell>(clean.length)
    var st = DEFAULT_CELL_STYLE
    var i = 0
    val n = clean.length
    while (i < n) {
        if (clean[i] == '\u001B' && i + 1 < n && clean[i + 1] == '[') {
            var j = i + 2
            while (j < n && clean[j].code !in 0x40..0x7E) j++
            if (j < n && clean[j] == 'm') {
                st = AnsiPalette.applySgr(st, clean.substring(i + 2, j), isDark)
                i = j + 1
                continue
            } else if (j < n) {
                i = j + 1
                continue
            }
        }
        val ch = clean[i]
        if (ch == '\t') {
            val spaces = 8 - (cells.size % 8)
            repeat(spaces) { cells.add(TermCell(' ', st)) }
        } else if (ch.code >= 32) {
            cells.add(TermCell(ch, st))
        }
        i++
    }
    var end = cells.size
    while (end > 0 && cells[end - 1].ch == ' ' && cells[end - 1].style == DEFAULT_CELL_STYLE) end--
    return if (end == 0) EMPTY_CELLS else Array(end) { cells[it] }
}
