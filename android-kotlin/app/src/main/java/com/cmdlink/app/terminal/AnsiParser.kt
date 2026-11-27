package com.cmdlink.app.terminal

/**
 * Pure-Kotlin VT100/xterm ANSI parser backed by TerminalGrid (150,000-line cached scrollback).
 */
class TerminalBuffer(
    cols: Int = 80,
    rows: Int = 30,
    maxScrollback: Int = 150_000
) {
    private val grid = TerminalGrid(
        cols = cols.coerceIn(32, 240),
        rows = rows.coerceIn(6, 120),
        maxScrollback = maxScrollback.coerceAtLeast(100)
    )
    private var curStyle = DEFAULT_CELL_STYLE
    private var styleIsDark = true
    private var lastOscTitle: String? = null
    private val pendingEscape = StringBuilder()

    @Volatile
    var bracketedPasteEnabled: Boolean = false
        private set

    val isInAltScreen: Boolean
        get() = grid.inAltScreen

    fun clear() {
        grid.clearAll()
        curStyle = DEFAULT_CELL_STYLE
        pendingEscape.setLength(0)
        bracketedPasteEnabled = false
    }

    fun hasContent(): Boolean = grid.hasContent()
    fun screenSnapshotCount(): Int = grid.screenSnapshotLines.size
    fun resize(newCols: Int, newRows: Int) = grid.resize(newCols, newRows)

    fun replaceScreen(ansiScreen: String, skipTopLines: Int = 0, startOffset: Long = 0L) {
        grid.screenSnapshotMode = true
        grid.screenSnapshotStartOffset = startOffset
        val split = ansiScreen.split('\n')
        val from = skipTopLines.coerceIn(0, split.size)
        val out = ArrayList<String>((split.size - from).coerceAtLeast(0))
        for (i in from until split.size) out.add(split[i].trimEnd('\r'))
        grid.screenSnapshotLines = out
    }

    fun clearScreenPrepended() = grid.clearScreenPrepended()

    fun promoteScreenHeadLines(skipInOld: Int, count: Int, isDark: Boolean): Int =
        grid.promoteScreenHeadLines(skipInOld, count, isDark)

    fun isHistoryFull(mode: String): Boolean =
        if (mode == "screen") grid.screenPrependedLines.size >= grid.maxHistoryLines
        else grid.scrollback.size >= grid.maxHistoryLines

    fun setStreamSnapshot(ansiData: String, initCols: Int, initRows: Int, isDark: Boolean) {
        styleIsDark = isDark
        grid.resetDimensions(initCols, initRows)
        clear()
        appendStream(ansiData, isDark)
    }

    fun mergeReconnectSnapshot(ansiData: String, initCols: Int, initRows: Int, isDark: Boolean) {
        styleIsDark = isDark
        pendingEscape.setLength(0)
        if (!grid.hasContent()) {
            setStreamSnapshot(ansiData, initCols, initRows, isDark)
            return
        }
        val temp = TerminalBuffer(initCols, initRows, maxScrollback = 150_000)
        temp.appendStream(ansiData, isDark)
        bracketedPasteEnabled = temp.bracketedPasteEnabled
        if (temp.grid.inAltScreen) {
            if (!grid.inAltScreen) grid.switchAltScreen(true)
            grid.replaceActiveGridFrom(temp.grid.grid, temp.grid.cursorRow, temp.grid.cursorCol)
            return
        }
        if (grid.inAltScreen) grid.switchAltScreen(false)

        val tempRows = ArrayList<Array<TermCell>>(temp.grid.scrollback.size + temp.grid.rows)
        for (line in temp.grid.scrollback) tempRows.add(line.cells)
        val tempLast = maxOf(temp.grid.lastNonEmptyRow(), temp.grid.cursorRow)
        for (r in 0..tempLast) tempRows.add(temp.grid.grid[r])
        if (tempRows.isEmpty()) return

        val curLast = maxOf(grid.lastNonEmptyRow(), grid.cursorRow)
        val gridPlain = (0..curLast).map { rowPlainText(grid.grid[it]) }
        val match = findAnchorMatch(gridPlain, tempRows)

        if (match == null) {
            for (r in 0..curLast) grid.archiveRow(grid.grid[r])
            grid.grid = grid.emptyGrid(grid.rows, grid.cols)
            grid.cursorRow = 0
            grid.grid[0] = fitRowWidth(tempRows[0], grid.cols)
            for (idx in 1 until tempRows.size) appendRowToGrid(tempRows[idx])
        } else {
            val (matchedLocalRow, matchedTempIdx) = match
            for (r in 0 until matchedLocalRow) grid.archiveRow(grid.grid[r])
            grid.grid = grid.emptyGrid(grid.rows, grid.cols)
            grid.cursorRow = 0
            grid.grid[0] = fitRowWidth(tempRows[matchedTempIdx], grid.cols)
            for (idx in (matchedTempIdx + 1) until tempRows.size) {
                appendRowToGrid(tempRows[idx])
            }
        }
        grid.cursorCol = temp.grid.cursorCol.coerceIn(0, grid.cols - 1)
        grid.wrapPending = false
    }

    fun appendStream(chunk: String, isDark: Boolean): String? {
        grid.screenSnapshotMode = false
        styleIsDark = isDark
        lastOscTitle = null

        val input = if (pendingEscape.isNotEmpty()) {
            val combined = pendingEscape.toString() + chunk
            pendingEscape.setLength(0)
            combined
        } else {
            chunk
        }

        var i = 0
        val n = input.length
        while (i < n) {
            when (val c = input[i]) {
                '\u001B' -> {
                    val consumed = handleEscape(input, i)
                    if (consumed < 0) {
                        pendingEscape.append(input.substring(i))
                        break
                    }
                    i = consumed
                }
                '\r' -> { grid.cursorCol = 0; grid.wrapPending = false; i++ }
                '\n' -> { grid.lineFeed(); i++ }
                '\b' -> { if (grid.cursorCol > 0) grid.cursorCol--; grid.wrapPending = false; i++ }
                '\t' -> {
                    grid.cursorCol = (((grid.cursorCol / 8) + 1) * 8).coerceAtMost(grid.cols - 1)
                    grid.wrapPending = false
                    i++
                }
                else -> { if (c.code >= 32 && c.code != 0x7F && c.code !in 0x80..0x9F) grid.putChar(c, curStyle); i++ }
            }
        }
        return lastOscTitle
    }

    private fun handleEscape(s: String, start: Int): Int {
        val n = s.length
        if (start + 1 >= n) return -1
        return when (s[start + 1]) {
            '[' -> handleCsi(s, start)
            ']' -> handleOsc(s, start)
            'P', '_', '^', 'X' -> skipStringEscape(s, start)
            '(', ')', '*', '+' -> if (start + 2 < n) start + 3 else -1
            '7' -> { grid.savedRow = grid.cursorRow; grid.savedCol = grid.cursorCol; start + 2 }
            '8' -> {
                grid.cursorRow = grid.savedRow.coerceIn(0, grid.rows - 1)
                grid.cursorCol = grid.savedCol.coerceIn(0, grid.cols - 1)
                grid.wrapPending = false
                start + 2
            }
            'D' -> { grid.lineFeed(); start + 2 }
            'E' -> { grid.cursorCol = 0; grid.lineFeed(); start + 2 }
            'M' -> { grid.reverseIndex(); start + 2 }
            'c' -> {
                if (grid.preserveHistoryMode) {
                    grid.softResetPreservingHistory()
                    curStyle = DEFAULT_CELL_STYLE
                    bracketedPasteEnabled = false
                } else {
                    clear()
                }
                start + 2
            }
            else -> start + 2
        }
    }

    private fun skipStringEscape(s: String, start: Int): Int {
        val n = s.length
        var j = start + 2
        while (j < n) {
            val ch = s[j]
            if (ch == '\u0007' || ch == '\u009C' || ch == '\u0018' || ch == '\u001A') return j + 1
            if (ch == '\u001B' && j + 1 < n && s[j + 1] == '\\') return j + 2
            if (j - start >= 4096) return if (ch == '\u001B') j else j + 1
            j++
        }
        return -1
    }

    private fun handleOsc(s: String, start: Int): Int {
        val n = s.length
        var j = start + 2
        while (j < n) {
            val ch = s[j]
            if (ch == '\u0007' || ch == '\u009C') {
                parseOsc(s.substring(start + 2, j))
                return j + 1
            }
            if (ch == '\u0018' || ch == '\u001A') return j + 1
            if (ch == '\u001B' && j + 1 < n && s[j + 1] == '\\') {
                parseOsc(s.substring(start + 2, j))
                return j + 2
            }
            if (j - start >= 4096) return if (ch == '\u001B') j else j + 1
            j++
        }
        return -1
    }

    private fun parseOsc(payload: String) {
        if (payload.startsWith("0;") || payload.startsWith("2;")) {
            val t = payload.substring(2).trim()
            if (t.isNotEmpty()) lastOscTitle = t
        }
    }

    private fun handleCsi(s: String, start: Int): Int {
        val n = s.length
        var j = start + 2
        while (j < n && s[j].code !in 0x40..0x7E) {
            val ch = s[j]
            if (ch == '\u001B') return j
            if (ch == '\u0018' || ch == '\u001A') return j + 1
            if (j - start > 128) return j + 1
            j++
        }
        if (j >= n) return -1

        val rawParams = s.substring(start + 2, j)
        val cmd = s[j]
        val isPrivate = rawParams.startsWith("?")
        val isSecondary = rawParams.startsWith(">") || rawParams.startsWith("=") || rawParams.startsWith("<") || rawParams.startsWith("!")
        val cleanParams = if (isPrivate || isSecondary) rawParams.substring(1) else rawParams
        val parts = if (cleanParams.isEmpty()) emptyList() else cleanParams.split(';')
        fun p(idx: Int, def: Int): Int = parts.getOrNull(idx)?.toIntOrNull()?.takeIf { it > 0 } ?: def
        fun p0(idx: Int, def: Int): Int = parts.getOrNull(idx)?.toIntOrNull() ?: def

        if (isPrivate) {
            if (cmd == 'h' || cmd == 'l') {
                val enable = cmd == 'h'
                for (tok in parts) {
                    when (tok.toIntOrNull()) {
                        1, 2026 -> Unit
                        1049, 47, 1047 -> grid.switchAltScreen(enable)
                        2004 -> bracketedPasteEnabled = enable
                    }
                }
            }
            return j + 1
        }
        if (isSecondary) return j + 1

        when (cmd) {
            'm' -> curStyle = AnsiPalette.applySgr(curStyle, cleanParams, styleIsDark)
            'H', 'f' -> {
                grid.cursorRow = (p(0, 1) - 1).coerceIn(0, grid.rows - 1)
                grid.cursorCol = (p(1, 1) - 1).coerceIn(0, grid.cols - 1)
                grid.wrapPending = false
            }
            'A' -> { grid.cursorRow = (grid.cursorRow - p(0, 1)).coerceAtLeast(0); grid.wrapPending = false }
            'B' -> { grid.cursorRow = (grid.cursorRow + p(0, 1)).coerceAtMost(grid.rows - 1); grid.wrapPending = false }
            'C' -> { grid.cursorCol = (grid.cursorCol + p(0, 1)).coerceAtMost(grid.cols - 1); grid.wrapPending = false }
            'D' -> { grid.cursorCol = (grid.cursorCol - p(0, 1)).coerceAtLeast(0); grid.wrapPending = false }
            'E' -> { grid.cursorRow = (grid.cursorRow + p(0, 1)).coerceAtMost(grid.rows - 1); grid.cursorCol = 0; grid.wrapPending = false }
            'F' -> { grid.cursorRow = (grid.cursorRow - p(0, 1)).coerceAtLeast(0); grid.cursorCol = 0; grid.wrapPending = false }
            'G', '`' -> { grid.cursorCol = (p(0, 1) - 1).coerceIn(0, grid.cols - 1); grid.wrapPending = false }
            'd' -> { grid.cursorRow = (p(0, 1) - 1).coerceIn(0, grid.rows - 1); grid.wrapPending = false }
            'J' -> grid.eraseDisplay(p0(0, 0))
            'K' -> grid.eraseLine(p0(0, 0))
            'X' -> {
                val cnt = p(0, 1)
                for (x in grid.cursorCol until (grid.cursorCol + cnt).coerceAtMost(grid.cols)) {
                    grid.grid[grid.cursorRow][x] = TermCell()
                }
            }
            'L' -> repeat(p(0, 1).coerceAtMost(grid.rows)) {
                for (r in grid.scrollBottom downTo grid.cursorRow + 1) grid.grid[r] = grid.grid[r - 1]
                grid.grid[grid.cursorRow] = grid.emptyRow()
            }
            'M' -> repeat(p(0, 1).coerceAtMost(grid.rows)) {
                for (r in grid.cursorRow until grid.scrollBottom) grid.grid[r] = grid.grid[r + 1]
                grid.grid[grid.scrollBottom] = grid.emptyRow()
            }
            'P' -> {
                val cnt = p(0, 1).coerceAtMost(grid.cols - grid.cursorCol)
                val row = grid.grid[grid.cursorRow]
                for (x in grid.cursorCol until grid.cols - cnt) row[x] = row[x + cnt]
                for (x in grid.cols - cnt until grid.cols) row[x] = TermCell()
            }
            '@' -> {
                val cnt = p(0, 1).coerceAtMost(grid.cols - grid.cursorCol)
                val row = grid.grid[grid.cursorRow]
                for (x in grid.cols - 1 downTo grid.cursorCol + cnt) row[x] = row[x - cnt]
                for (x in grid.cursorCol until grid.cursorCol + cnt) row[x] = TermCell()
            }
            'S' -> grid.scrollUp(p(0, 1))
            'T' -> grid.scrollDown(p(0, 1))
            'r' -> {
                val top = (p(0, 1) - 1).coerceIn(0, grid.rows - 1)
                val bot = (p(1, grid.rows) - 1).coerceIn(top, grid.rows - 1)
                grid.scrollTop = top
                grid.scrollBottom = bot
                grid.cursorRow = 0
                grid.cursorCol = 0
                grid.wrapPending = false
            }
            's' -> { grid.savedRow = grid.cursorRow; grid.savedCol = grid.cursorCol }
            'u' -> {
                grid.cursorRow = grid.savedRow.coerceIn(0, grid.rows - 1)
                grid.cursorCol = grid.savedCol.coerceIn(0, grid.cols - 1)
                grid.wrapPending = false
            }
        }
        return j + 1
    }

    fun prependStreamHistory(rawAnsi: String, isDark: Boolean): Int {
        styleIsDark = isDark
        if (rawAnsi.isEmpty() || isHistoryFull("stream")) return 0
        val temp = TerminalBuffer(grid.cols, grid.rows, maxScrollback = 50_000)
        temp.grid.preserveHistoryMode = true
        temp.appendStream(rawAnsi, isDark)
        var lastUsedRow = -1
        for (r in temp.grid.rows - 1 downTo 0) {
            if (temp.grid.grid[r].any { it.ch != ' ' || it.style.bg != null }) {
                lastUsedRow = r
                break
            }
        }
        val count = temp.grid.scrollback.size + if (lastUsedRow >= 0) lastUsedRow + 1 else 0
        if (count == 0) return 0
        val collected = ArrayList<Array<TermCell>>(count)
        for (line in temp.grid.scrollback) collected.add(line.cells)
        if (lastUsedRow >= 0) {
            for (r in 0..lastUsedRow) collected.add(temp.grid.grid[r])
        }
        return grid.prependScrollbackCells(collected)
    }

    fun prependScreenHistory(rawAnsi: String, isDark: Boolean, expectedLines: Int = -1): Int {
        styleIsDark = isDark
        if (rawAnsi.isEmpty() || isHistoryFull("screen")) return 0
        val split = rawAnsi.split('\n')
        val lines = if (expectedLines > 0 && split.size == expectedLines + 1 && split.last().isEmpty()) {
            split.subList(0, expectedLines)
        } else {
            split
        }
        return grid.prependScreenLines(lines, isDark)
    }

    fun prependHistory(rawAnsi: String, mode: String, isDark: Boolean, expectedLines: Int = -1): Int =
        if (mode == "screen") prependScreenHistory(rawAnsi, isDark, expectedLines)
        else prependStreamHistory(rawAnsi, isDark)

    fun renderSnapshot(
        version: Long,
        isDark: Boolean,
        prependedDelta: Int = 0,
        prependSeq: Long = 0L
    ): TerminalLinesSnapshot = grid.renderSnapshot(version, isDark, prependedDelta, prependSeq)
    fun plainText(): String = grid.plainText()

    private fun appendRowToGrid(src: Array<TermCell>) {
        if (grid.cursorRow < grid.rows - 1) grid.cursorRow++ else grid.scrollUp(1)
        grid.grid[grid.cursorRow] = fitRowWidth(src, grid.cols)
    }

    private fun findAnchorMatch(gridPlain: List<String>, tempRows: List<Array<TermCell>>): Pair<Int, Int>? {
        val tempPlain = tempRows.map { rowPlainText(it) }
        val nonBlankRows = gridPlain.indices.filter { gridPlain[it].isNotBlank() }
        if (nonBlankRows.isEmpty()) return null
        val maxAnchorEndOffset = minOf(1, nonBlankRows.lastIndex)
        for (skipEnd in 0..maxAnchorEndOffset) {
            val endLocalIdx = nonBlankRows[nonBlankRows.lastIndex - skipEnd]
            val startRow = (endLocalIdx - 5).coerceAtLeast(0)
            for (len in (endLocalIdx - startRow + 1) downTo 1) {
                val anchor = gridPlain.subList(endLocalIdx - len + 1, endLocalIdx + 1)
                if (anchor.all { it.isBlank() }) continue
                for (tEnd in tempPlain.lastIndex downTo len - 1) {
                    var ok = true
                    for (k in 0 until len) {
                        if (tempPlain[tEnd - len + 1 + k] != anchor[k]) {
                            ok = false
                            break
                        }
                    }
                    if (ok) return endLocalIdx to tEnd
                }
            }
        }
        return null
    }

    private fun fitRowWidth(src: Array<TermCell>, width: Int): Array<TermCell> {
        val row = grid.emptyRow(width)
        for (x in 0 until minOf(src.size, width)) row[x] = TermCell(src[x].ch, src[x].style)
        return row
    }
}
