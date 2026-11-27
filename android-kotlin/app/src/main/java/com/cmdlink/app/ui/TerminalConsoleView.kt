package com.cmdlink.app.ui

import android.os.SystemClock
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.DisableSelection
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.coroutines.coroutineContext
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch

private data class ScrollTrackState(
    val scrolling: Boolean,
    val firstIdx: Int,
    val firstOff: Int,
    val nearBottom: Boolean,
    val total: Int
)

@Composable
internal fun TerminalConsoleView(
    state: AppUiState,
    sessionId: String?,
    listState: LazyListState,
    onResizeTerminal: (cols: Int, rows: Int) -> Unit,
    onLoadMoreHistory: (Boolean) -> Unit,
    modifier: Modifier = Modifier
) {
    val wb = LocalWorkbench.current
    val scope = rememberCoroutineScope()
    val terminalLines = state.terminalSnapshot.lines
    val isWindowsTerminal = state.activeSession?.hostType == "windows_terminal"
    val showEndNotice = !state.hasMoreTerminalHistory &&
        (if (isWindowsTerminal) terminalLines.size > 30 else terminalLines.size > 45)
    val showTopBanner = terminalLines.isNotEmpty() && !state.terminalSnapshot.inAltScreen &&
        (state.loadingTerminalHistory || state.hasMoreTerminalHistory || showEndNotice)
    val headerOffset = if (showTopBanner) 1 else 0
    val lastItemIndex = (terminalLines.lastIndex + headerOffset).coerceAtLeast(0)
    val isNearBottom by remember {
        derivedStateOf {
            val total = listState.layoutInfo.totalItemsCount
            if (total == 0) return@derivedStateOf true
            val lastVisible = listState.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0
            lastVisible >= total - 3
        }
    }

    var initialScrollDone by remember(sessionId) { mutableStateOf(false) }
    var autoScrollPending by remember(sessionId) { mutableStateOf(true) }
    var userScrolledUp by remember(sessionId) { mutableStateOf(false) }
    var wasPinnedToBottom by remember(sessionId) { mutableStateOf(true) }
    var prevInAltScreen by remember(sessionId) { mutableStateOf(false) }
    var prevTotalItems by remember(sessionId) { mutableStateOf(0) }
    var handledPrependSeq by remember(sessionId) { mutableStateOf(0L) }
    var justAnchoredVersion by remember(sessionId) { mutableStateOf(0L) }
    var anchorLineId by remember(sessionId) { mutableStateOf<Long?>(null) }
    var anchorScrollOffset by remember(sessionId) { mutableStateOf(0) }
    var lastAutoLoadMs by remember(sessionId) { mutableStateOf(0L) }
    val latestSnapshot by rememberUpdatedState(state.terminalSnapshot)
    val latestHeaderOffset by rememberUpdatedState(headerOffset)
    val latestLines by rememberUpdatedState(terminalLines)
    val latestAutoScroll by rememberUpdatedState(state.autoScroll)

    suspend fun scrollToItemSafe(index: Int, offset: Int = 0, respectUserScroll: Boolean = true) {
        try {
            listState.scrollToItem(index, offset)
        } catch (_: CancellationException) {
            coroutineContext.ensureActive()
            if (!respectUserScroll || !listState.isScrollInProgress) {
                listState.requestScrollToItem(index, offset)
            }
        }
    }

    suspend fun anchorBottomIfPinned(lineCount: Int, hOff: Int, autoScroll: Boolean) {
        if (lineCount == 0) return
        val curTotal = lineCount + hOff
        val targetLast = (lineCount - 1 + hOff).coerceAtLeast(0)
        val lastVisible = listState.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0
        val wasNearBottom = !initialScrollDone ||
            prevTotalItems == 0 ||
            (!userScrolledUp && (lastVisible >= prevTotalItems - 4 || isNearBottom || wasPinnedToBottom))
        if (autoScroll && (wasNearBottom || autoScrollPending)) {
            if (listState.isScrollInProgress) {
                if (!userScrolledUp) autoScrollPending = true
                return
            }
            autoScrollPending = true
            scrollToItemSafe(targetLast)
            initialScrollDone = true
            prevTotalItems = curTotal
            autoScrollPending = false
            wasPinnedToBottom = true
            userScrolledUp = false
        }
    }

    LaunchedEffect(listState, sessionId) {
        var wasScrolling = false
        var idleIdx = 0
        var idleOff = 0
        var anchorIdx = 0
        var anchorOff = 0
        snapshotFlow {
            ScrollTrackState(
                scrolling = listState.isScrollInProgress,
                firstIdx = listState.firstVisibleItemIndex,
                firstOff = listState.firstVisibleItemScrollOffset,
                nearBottom = isNearBottom,
                total = listState.layoutInfo.totalItemsCount
            )
        }.collect { (scrolling, firstIdx, firstOff, nearBottom, total) ->
            if (scrolling) {
                val startIdx = if (!wasScrolling) (if (total > 0) idleIdx else firstIdx) else anchorIdx
                val startOff = if (!wasScrolling) (if (total > 0) idleOff else firstOff) else anchorOff
                wasScrolling = true
                val movedUp = firstIdx < startIdx || (firstIdx == startIdx && firstOff < startOff)
                if (movedUp && !nearBottom) {
                    userScrolledUp = true
                    autoScrollPending = false
                    wasPinnedToBottom = false
                } else if (nearBottom) {
                    userScrolledUp = false
                    wasPinnedToBottom = true
                }
                anchorIdx = firstIdx
                anchorOff = firstOff
            } else if (wasScrolling) {
                wasScrolling = false
                if (nearBottom) {
                    userScrolledUp = false
                    wasPinnedToBottom = true
                    autoScrollPending = true
                } else {
                    userScrolledUp = true
                    autoScrollPending = false
                    wasPinnedToBottom = false
                }
                idleIdx = firstIdx
                idleOff = firstOff
            } else if (total > 0) {
                idleIdx = firstIdx
                idleOff = firstOff
                if (userScrolledUp && nearBottom && latestSnapshot.prependSeq <= handledPrependSeq) {
                    userScrolledUp = false
                    wasPinnedToBottom = true
                    autoScrollPending = true
                }
            }
        }
    }

    LaunchedEffect(listState, sessionId) {
        snapshotFlow {
            if (latestSnapshot.prependSeq != handledPrependSeq) null
            else Triple(listState.firstVisibleItemIndex, listState.firstVisibleItemScrollOffset, listState.layoutInfo.totalItemsCount)
        }.collect { info ->
            val (firstIdx, firstOffset, total) = info ?: return@collect
            if (total > 0) {
                val hOff = latestHeaderOffset
                val lines = latestLines
                if (lines.isNotEmpty()) {
                    if (firstIdx < hOff) {
                        anchorLineId = lines[0].id
                        anchorScrollOffset = 0
                    } else {
                        anchorLineId = lines[(firstIdx - hOff).coerceIn(0, lines.lastIndex)].id
                        anchorScrollOffset = firstOffset
                    }
                }
            }
        }
    }

    LaunchedEffect(sessionId, listState, state.terminalSnapshot.prependSeq) {
        val snap = state.terminalSnapshot
        if (snap.prependSeq == 0L) {
            handledPrependSeq = 0L; justAnchoredVersion = 0L; anchorLineId = null; anchorScrollOffset = 0; return@LaunchedEffect
        }
        if (snap.prependSeq > handledPrependSeq && (anchorLineId != null || (initialScrollDone && snap.prependedDelta > 0))) {
            val targetLineIdx = anchorLineId?.let { id -> terminalLines.indexOfFirst { it.id == id } } ?: -1
            if (targetLineIdx >= 0) {
                val targetItemIdx = targetLineIdx + headerOffset
                if (listState.firstVisibleItemIndex != targetItemIdx || listState.firstVisibleItemScrollOffset != anchorScrollOffset) {
                    scrollToItemSafe(targetItemIdx, anchorScrollOffset, respectUserScroll = false)
                }
                justAnchoredVersion = snap.version
            } else if (snap.prependedDelta > 0) {
                scrollToItemSafe((listState.firstVisibleItemIndex + snap.prependedDelta).coerceAtLeast(0), listState.firstVisibleItemScrollOffset, respectUserScroll = false)
                justAnchoredVersion = snap.version
            }
            handledPrependSeq = snap.prependSeq
            prevTotalItems = terminalLines.size + headerOffset
        } else {
            handledPrependSeq = snap.prependSeq
        }
    }

    LaunchedEffect(sessionId, state.terminalSnapshot.version, state.autoScroll, listState.isScrollInProgress) {
        if (terminalLines.isEmpty()) {
            initialScrollDone = false
            prevTotalItems = 0
            autoScrollPending = true
            userScrolledUp = false
            wasPinnedToBottom = true
            return@LaunchedEffect
        }
        val snap = state.terminalSnapshot
        val curTotal = terminalLines.size + headerOffset
        val lastVisible = listState.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0
        if (!prevInAltScreen && snap.inAltScreen) {
            userScrolledUp = false
            wasPinnedToBottom = true
            autoScrollPending = true
        }
        prevInAltScreen = snap.inAltScreen
        if (userScrolledUp && curTotal < prevTotalItems && (isNearBottom || lastVisible >= curTotal - 3)) {
            userScrolledUp = false
            wasPinnedToBottom = true
            autoScrollPending = true
        }
        val skipPrepend = snap.prependedDelta > 0 || justAnchoredVersion == snap.version || (snap.prependSeq > handledPrependSeq && anchorLineId != null)
        val wasNearBottom = !initialScrollDone ||
            prevTotalItems == 0 ||
            (!userScrolledUp && (lastVisible >= prevTotalItems - 4 || isNearBottom || wasPinnedToBottom))
        if (state.autoScroll && (wasNearBottom || autoScrollPending) && (!initialScrollDone || !skipPrepend)) {
            if (listState.isScrollInProgress) {
                if (userScrolledUp && !isNearBottom) {
                    autoScrollPending = false
                    wasPinnedToBottom = false
                } else if (!userScrolledUp) {
                    autoScrollPending = true
                }
                return@LaunchedEffect
            }
            autoScrollPending = true
            scrollToItemSafe(lastItemIndex)
            initialScrollDone = true
            prevTotalItems = curTotal
            autoScrollPending = false
            wasPinnedToBottom = true
            userScrolledUp = false
        } else if (!listState.isScrollInProgress && (!autoScrollPending || skipPrepend || !state.autoScroll)) {
            initialScrollDone = true
            prevTotalItems = curTotal
            if (skipPrepend && wasPinnedToBottom) autoScrollPending = false
        }
    }

    LaunchedEffect(
        sessionId,
        listState,
        state.wsConnected,
        state.historyAutoLoadPaused,
        state.hasMoreTerminalHistory,
        state.loadingTerminalHistory,
        initialScrollDone,
        state.terminalSnapshot.inAltScreen,
        terminalLines.isNotEmpty()
    ) {
        if (!state.wsConnected || state.historyAutoLoadPaused || !state.hasMoreTerminalHistory ||
            state.loadingTerminalHistory || !initialScrollDone || state.terminalSnapshot.inAltScreen || terminalLines.isEmpty()
        ) {
            return@LaunchedEffect
        }
        snapshotFlow {
            if (latestSnapshot.prependSeq > handledPrependSeq) null else listState.firstVisibleItemIndex
        }.collect { firstIdx ->
            if (firstIdx == null || firstIdx > 15) return@collect
            val elapsed = SystemClock.elapsedRealtime() - lastAutoLoadMs
            if (elapsed < 120L) delay(120L - elapsed)
            if (state.wsConnected && !state.historyAutoLoadPaused && state.hasMoreTerminalHistory &&
                !state.loadingTerminalHistory && initialScrollDone && !state.terminalSnapshot.inAltScreen &&
                terminalLines.isNotEmpty() && latestSnapshot.prependSeq <= handledPrependSeq &&
                listState.firstVisibleItemIndex <= 15
            ) {
                lastAutoLoadMs = SystemClock.elapsedRealtime()
                onLoadMoreHistory(false)
            }
        }
    }

    BoxWithConstraints(modifier = modifier.fillMaxSize().background(wb.terminalBg)) {
        val fitCols = ((maxWidth.value - 20f) / (state.fontSp * 0.62f)).toInt().coerceIn(36, 160)
        val fitRows = ((maxHeight.value - 20f) / (state.fontSp * 1.40f)).toInt().coerceIn(6, 60)
        LaunchedEffect(fitCols, fitRows, state.wsConnected, state.terminalMode) {
            if (state.wsConnected && state.terminalMode == "stream") {
                delay(120)
                onResizeTerminal(fitCols, fitRows)
            }
        }
        LaunchedEffect(sessionId, maxHeight, fitRows) {
            anchorBottomIfPinned(terminalLines.size, headerOffset, state.autoScroll)
        }
        LaunchedEffect(sessionId, listState) {
            snapshotFlow { listState.layoutInfo.viewportSize.height }
                .distinctUntilChanged()
                .collect { vpHeight ->
                    if (vpHeight > 0) anchorBottomIfPinned(latestLines.size, latestHeaderOffset, latestAutoScroll)
                }
        }
        val hScroll = rememberScrollState()
        LaunchedEffect(state.wordWrap) {
            if (state.wordWrap && hScroll.value != 0) hScroll.scrollTo(0)
        }
        val textMeasurer = rememberTextMeasurer()
        val density = LocalDensity.current
        val monoStyle = remember(state.fontSp) {
            TextStyle(
                fontFamily = FontFamily.Monospace,
                fontSize = state.fontSp.sp,
                lineHeight = (state.fontSp * 1.38f).sp
            )
        }
        val maxConstraintsHeight = constraints.maxHeight
        val wideWidth = remember(state.terminalSnapshot.version, state.wordWrap, state.fontSp, maxWidth, maxConstraintsHeight, density) {
            if (state.wordWrap || terminalLines.isEmpty()) {
                maxWidth
            } else {
                var longestIdx = 0
                var longestLen = 0
                for (i in terminalLines.indices) {
                    val len = terminalLines[i].text.length
                    if (len > longestLen) {
                        longestLen = len
                        longestIdx = i
                    }
                }
                if (longestLen == 0) {
                    maxWidth
                } else {
                    val longestText = terminalLines[longestIdx].text
                    val sample = if (longestText.length > 4000) longestText.subSequence(0, 4000) else longestText
                    val px = textMeasurer.measure(
                        text = sample,
                        style = monoStyle,
                        softWrap = false,
                        maxLines = 1
                    ).size.width
                    val maxAllowedPx = if (maxConstraintsHeight < 8192) 200_000 else 65_000
                    val scaledPx = if (longestText.length > 4000) {
                        ((px.toDouble() * longestText.length) / 4000.0).coerceAtMost(maxAllowedPx.toDouble()).toInt()
                    } else {
                        px.coerceAtMost(maxAllowedPx)
                    }
                    val maxWidthPx = with(density) { maxWidth.roundToPx() }
                    val padPx = with(density) { 28.dp.roundToPx() }
                    val targetPx = (scaledPx + padPx).coerceAtMost(maxOf(maxAllowedPx, maxWidthPx)).coerceAtLeast(maxWidthPx)
                    with(density) { targetPx.toDp() }
                }
            }
        }

        if (terminalLines.isEmpty()) {
            Box(modifier = Modifier.fillMaxSize().padding(16.dp), contentAlignment = Alignment.TopStart) {
                Text(
                    text = if (state.wsConnected) "Connected. Waiting for console output..." else "Connecting to session...",
                    color = wb.inkSecondary,
                    fontFamily = FontFamily.Monospace,
                    fontSize = state.fontSp.sp
                )
            }
        } else {
            val viewportMod = if (state.wordWrap) Modifier.fillMaxSize() else Modifier.fillMaxSize().horizontalScroll(hScroll)
            val listMod = if (state.wordWrap) Modifier.fillMaxSize() else Modifier.width(wideWidth).fillMaxHeight()
            Box(modifier = viewportMod) {
                SelectionContainer {
                    LazyColumn(
                        state = listState,
                        modifier = listMod,
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 10.dp)
                    ) {
                        if (showTopBanner) {
                            item(key = "history_top_status") {
                                DisableSelection {
                                    TerminalHistoryBanner(
                                        loading = state.loadingTerminalHistory,
                                        hasMore = state.hasMoreTerminalHistory,
                                        autoLoadPaused = state.historyAutoLoadPaused,
                                        isWindowsTerminal = isWindowsTerminal,
                                        lineCount = terminalLines.size,
                                        wordWrap = state.wordWrap,
                                        onLoadMore = onLoadMoreHistory
                                    )
                                }
                            }
                        }
                        items(items = terminalLines, key = { it.id }) { line ->
                            Text(
                                text = line.text,
                                color = wb.inkPrimary,
                                fontFamily = FontFamily.Monospace,
                                fontSize = state.fontSp.sp,
                                lineHeight = (state.fontSp * 1.38f).sp,
                                softWrap = state.wordWrap
                            )
                        }
                    }
                }
            }
        }

        if (!isNearBottom && terminalLines.isNotEmpty()) {
            Surface(
                shape = RoundedCornerShape(20.dp),
                color = wb.surfaceAlt,
                shadowElevation = 4.dp,
                modifier = Modifier
                    .align(Alignment.BottomEnd)
                    .padding(12.dp)
                    .height(40.dp)
                    .clip(RoundedCornerShape(20.dp))
                    .clickable {
                        userScrolledUp = false
                        wasPinnedToBottom = true
                        autoScrollPending = true
                        scope.launch {
                            scrollToItemSafe(lastItemIndex)
                            prevTotalItems = terminalLines.size + headerOffset
                            autoScrollPending = false
                        }
                    }
            ) {
                Box(modifier = Modifier.padding(horizontal = 16.dp), contentAlignment = Alignment.Center) {
                    Text("Latest", color = wb.accentText, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
                }
            }
        }
    }
}
