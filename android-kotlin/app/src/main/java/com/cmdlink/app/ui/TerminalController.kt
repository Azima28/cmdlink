package com.cmdlink.app.ui

import com.cmdlink.app.data.CmdLinkClient
import com.cmdlink.app.data.HostConnection
import com.cmdlink.app.data.WsIncoming
import com.cmdlink.app.terminal.TerminalBuffer
import com.cmdlink.app.terminal.TerminalLinesSnapshot
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import okhttp3.WebSocket
import org.json.JSONObject
import java.util.concurrent.atomic.AtomicLong

data class TerminalUpdate(
    val snapshot: TerminalLinesSnapshot? = null, val title: String? = null, val mode: String? = null,
    val connected: Boolean? = null, val status: String? = null, val alive: Boolean? = null,
    val banner: String? = null, val hasMoreHistory: Boolean? = null, val loadingHistory: Boolean? = null,
    val historyAutoPaused: Boolean? = null
)

class TerminalController(
    private val client: CmdLinkClient,
    private val scope: CoroutineScope,
    private val isDarkProvider: () -> Boolean,
    private val shouldAutoReconnect: () -> Boolean,
    private val onUpdate: (TerminalUpdate) -> Unit
) {
    private sealed class OutgoingOp {
        data class Frame(val json: String) : OutgoingOp()
        data class Paste(val text: String, val submitWithEnter: Boolean, val targetWs: WebSocket?, val useBracketedPaste: Boolean = true) : OutgoingOp()
    }

    private sealed class BufferOp {
        data class Reset(val gen: Long, val conn: HostConnection, val sessionId: String, val mode: String, val clearBuffer: Boolean) : BufferOp()
        data class HardReset(val gen: Long) : BufferOp()
        data class WsEvent(val gen: Long, val event: WsIncoming) : BufferOp()
        data class Resize(val cols: Int, val rows: Int) : BufferOp()
        data object Clear : BufferOp()
        data class ReRender(val isDark: Boolean) : BufferOp()
        data class SetVisible(val visible: Boolean) : BufferOp()
        data class RequestHistory(val manual: Boolean = false) : BufferOp()
        data class HistoryTimeout(val gen: Long, val reqToken: Long) : BufferOp()
    }

    private val buffer = TerminalBuffer(cols = 80, rows = 30, maxScrollback = 150_000)
    private val bufferLock = Any()
    private val outgoing = Channel<OutgoingOp>(Channel.UNLIMITED)
    private val incoming = Channel<BufferOp>(Channel.UNLIMITED)
    private val parseDispatcher = Dispatchers.Default.limitedParallelism(1)
    private val activeGen = AtomicLong(0L)
    private val snapshotSeq = AtomicLong(1L)
    private val prependSeqGen = AtomicLong(0L)
    private val historyReqGen = AtomicLong(0L)

    @Volatile private var ws: WebSocket? = null
    private var reconnectJob: Job? = null
    private var historyTimeoutJob: Job? = null
    private var activeSessionKey: String? = null
    @Volatile private var currentMode: String = "stream"
    @Volatile private var uiVisible: Boolean = true
    @Volatile var viewportCols: Int = 80; private set
    @Volatile var viewportRows: Int = 30; private set

    fun setVisible(visible: Boolean) {
        if (uiVisible == visible) return
        uiVisible = visible; incoming.trySend(BufferOp.SetVisible(visible))
    }

    init {
        scope.launch(Dispatchers.IO) {
            for (op in outgoing) when (op) {
                is OutgoingOp.Frame -> ws?.send(op.json)
                is OutgoingOp.Paste -> executePastedText(op.text, op.submitWithEnter, op.targetWs, op.useBracketedPaste)
            }
        }
        scope.launch(parseDispatcher) { runEventLoop() }
    }

    fun open(conn: HostConnection, sessionId: String, mode: String) {
        close()
        val hostId = conn.irohNodeId.ifBlank { conn.hostName.ifBlank { conn.host } }
        val nextKey = "$hostId:$sessionId"
        val shouldClear = nextKey != activeSessionKey
        activeSessionKey = nextKey; currentMode = mode
        val gen = activeGen.incrementAndGet()
        incoming.trySend(BufferOp.Reset(gen, conn, sessionId, mode, shouldClear))
        ws = client.openTerminalWebSocket(conn, sessionId) { ev -> incoming.trySend(BufferOp.WsEvent(gen, ev)) }
    }

    fun close(clearSessionKey: Boolean = false) {
        reconnectJob?.cancel(); reconnectJob = null
        historyTimeoutJob?.cancel(); historyTimeoutJob = null
        historyReqGen.incrementAndGet()
        val gen = activeGen.incrementAndGet()
        val oldWs = ws; ws = null
        try { oldWs?.close(1000, "Close") } catch (_: Exception) {}
        if (clearSessionKey) {
            activeSessionKey = null
            incoming.trySend(BufferOp.HardReset(gen))
        }
    }

    fun requestOlderHistory(manual: Boolean = false) { incoming.trySend(BufferOp.RequestHistory(manual)) }
    fun isBracketedPaste(): Boolean = buffer.bracketedPasteEnabled
    fun sendRaw(data: String) { outgoing.trySend(OutgoingOp.Frame(JSONObject().put("type", "input").put("data", data).toString())) }

    fun sendKey(key: String, ctrl: Boolean, alt: Boolean, shift: Boolean, win: Boolean) {
        val json = JSONObject().put("type", "key").put("key", key).put("ctrl", ctrl).put("alt", alt).put("shift", shift).put("win", win).toString()
        outgoing.trySend(OutgoingOp.Frame(json))
    }

    fun sendPastedText(rawText: String, submitWithEnter: Boolean = false, useBracketedPaste: Boolean = true) {
        outgoing.trySend(OutgoingOp.Paste(rawText, submitWithEnter, ws, useBracketedPaste))
    }
    fun sendSignal(signal: String): Boolean = ws?.send(JSONObject().put("type", "signal").put("signal", signal).toString()) ?: false

    fun resize(cols: Int, rows: Int) {
        val c = cols.coerceIn(36, 180); val r = rows.coerceIn(6, 80)
        if (c == viewportCols && r == viewportRows) return
        viewportCols = c; viewportRows = r; incoming.trySend(BufferOp.Resize(c, r))
    }

    fun clearTerminal() {
        outgoing.trySend(OutgoingOp.Frame(JSONObject().put("type", "clear").toString()))
        incoming.trySend(BufferOp.Clear)
    }

    fun requestReRender(isDark: Boolean) { incoming.trySend(BufferOp.ReRender(isDark)) }
    fun plainText(): String = synchronized(bufferLock) { buffer.plainText() }

    private suspend fun executePastedText(rawText: String, submitWithEnter: Boolean, targetWs: WebSocket?, useBracketedPaste: Boolean = true) {
        if (targetWs == null || ws !== targetWs) return
        val normalized = rawText.replace("\r\n", "\n").replace('\r', '\n')
            .replace("\u001B[200~", "").replace("\u001B[201~", "")
        if (normalized.isEmpty()) {
            if (submitWithEnter) sendInputFrame(targetWs, "\r")
            return
        }
        if (useBracketedPaste && currentMode == "stream" && buffer.bracketedPasteEnabled) {
            if (!sendInputFrame(targetWs, "\u001B[200~")) return
            if (!streamChunks(targetWs, normalized, 10L)) return
            if (!sendInputFrame(targetWs, "\u001B[201~")) return
            if (submitWithEnter) { delay(40L); sendInputFrame(targetWs, "\r") }
        } else {
            if (!normalized.contains('\n') && normalized.length <= 512) {
                if (!sendInputFrame(targetWs, normalized)) return
            } else {
                val lines = normalized.split('\n')
                for (idx in lines.indices) {
                    val line = lines[idx]
                    if (line.isNotEmpty() && !streamChunks(targetWs, line, 20L)) return
                    if (idx < lines.lastIndex) { if (!sendInputFrame(targetWs, "\r")) return; delay(20L) }
                }
            }
            if (submitWithEnter) { delay(35L); sendInputFrame(targetWs, "\r") }
        }
    }

    private suspend fun streamChunks(targetWs: WebSocket, text: String, delayMs: Long): Boolean {
        var pos = 0
        while (pos < text.length) {
            if (ws !== targetWs) return false
            var end = (pos + 512).coerceAtMost(text.length)
            if (end < text.length && Character.isHighSurrogate(text[end - 1])) end--
            if (end <= pos) end = (pos + 1).coerceAtMost(text.length)
            if (!sendInputFrame(targetWs, text.substring(pos, end))) return false
            pos = end
            delay(delayMs)
        }
        return true
    }

    private fun sendInputFrame(targetWs: WebSocket, data: String): Boolean =
        ws === targetWs && targetWs.send(JSONObject().put("type", "input").put("data", data).toString())

    private suspend fun runEventLoop() {
        var actorConn: HostConnection? = null; var actorSessionId: String? = null; var actorMode = "stream"
        var actorConnected = false; var pendingReconnect = false; var bufferDirty = false
        var pendingHiddenRender = false; var urgentPublish = false; var darkOverride: Boolean? = null
        var pendingTitle: String? = null; var pendingMode: String? = null; var pendingConnected: Boolean? = null
        var pendingStatus: String? = null; var pendingAlive: Boolean? = null; var pendingBanner: String? = null
        var pendingHasMoreHistory: Boolean? = null; var pendingLoadingHistory: Boolean? = null
        var pendingHistoryAutoPaused: Boolean? = null; var reconnectGen: Long? = null
        var oldestHistoryOffset = 0L; var hasMoreHistory = false; var historyLoading = false
        var historyAutoPaused = false; var hasLoadedStreamHistory = false; var hasLoadedScreenHistory = false
        var screenLiveStartOffset = 0L; var loadedScreenEndOffset = 0L; var consecutiveEmptyChunks = 0
        var batchPrependedDelta = 0; var batchPrependSeq = 0L

        fun cancelHistoryWait() {
            historyTimeoutJob?.cancel(); historyTimeoutJob = null; historyReqGen.incrementAndGet()
            if (historyLoading) { historyLoading = false; pendingLoadingHistory = false }
        }

        fun resetHistoryState(clearBuf: Boolean) {
            cancelHistoryWait(); consecutiveEmptyChunks = 0
            if (clearBuf) synchronized(bufferLock) { buffer.clear() }
            oldestHistoryOffset = 0L; hasMoreHistory = false; historyAutoPaused = false
            hasLoadedStreamHistory = false; hasLoadedScreenHistory = false
            screenLiveStartOffset = 0L; loadedScreenEndOffset = 0L
            batchPrependedDelta = 0; batchPrependSeq = 0L; pendingReconnect = false
        }

        fun dispatchHistoryRequest() {
            val activeWs = ws
            if (!hasMoreHistory || historyLoading || oldestHistoryOffset <= 0L || actorConn == null || !actorConnected || activeWs == null) {
                if (historyLoading) { historyLoading = false; pendingLoadingHistory = false; urgentPublish = true }
                return
            }
            if (synchronized(bufferLock) { buffer.isHistoryFull(actorMode) }) {
                hasMoreHistory = false; pendingHasMoreHistory = false
                historyLoading = false; pendingLoadingHistory = false; urgentPublish = true
                return
            }
            historyLoading = true; pendingLoadingHistory = true; urgentPublish = true
            val reqGen = activeGen.get(); val reqToken = historyReqGen.incrementAndGet()
            val limit = if (actorMode == "screen") 300 else 131072
            val payload = JSONObject().put("type", "history").put("before", oldestHistoryOffset).put("limit", limit).toString()
            outgoing.trySend(OutgoingOp.Frame(payload))
            scheduleHistoryTimeout(reqGen, reqToken)
        }

        fun processOp(op: BufferOp) {
            val isDark = darkOverride ?: isDarkProvider()
            when (op) {
                is BufferOp.Reset -> {
                    if (op.gen != activeGen.get()) return
                    actorConn = op.conn; actorSessionId = op.sessionId; actorMode = op.mode; actorConnected = false
                    if (op.clearBuffer) {
                        resetHistoryState(true); pendingHasMoreHistory = false; pendingHistoryAutoPaused = false
                        bufferDirty = true; urgentPublish = true
                    } else { cancelHistoryWait(); consecutiveEmptyChunks = 0; pendingReconnect = true }
                }
                is BufferOp.HardReset -> {
                    resetHistoryState(true); actorConn = null; actorSessionId = null; actorConnected = false
                    bufferDirty = false; pendingHiddenRender = false; urgentPublish = false; darkOverride = null
                    pendingTitle = null; pendingMode = null; pendingAlive = null; pendingBanner = null; reconnectGen = null
                    val sameGen = op.gen == activeGen.get()
                    pendingConnected = if (sameGen) false else null; pendingStatus = if (sameGen) "Disconnected" else null
                    pendingHasMoreHistory = if (sameGen) false else null; pendingLoadingHistory = if (sameGen) false else null
                    pendingHistoryAutoPaused = if (sameGen) false else null
                    if (sameGen) urgentPublish = true
                }
                is BufferOp.Clear -> {
                    resetHistoryState(true); pendingHasMoreHistory = false; pendingHistoryAutoPaused = false
                    bufferDirty = true; urgentPublish = true
                }
                is BufferOp.ReRender -> { darkOverride = op.isDark; bufferDirty = true; urgentPublish = true }
                is BufferOp.SetVisible -> if (op.visible && pendingHiddenRender) { bufferDirty = true; urgentPublish = true }
                is BufferOp.RequestHistory -> {
                    if (op.manual) {
                        historyAutoPaused = false; pendingHistoryAutoPaused = false; consecutiveEmptyChunks = 0; urgentPublish = true
                    } else if (historyAutoPaused) return
                    consecutiveEmptyChunks = 0; dispatchHistoryRequest()
                }
                is BufferOp.HistoryTimeout -> if (op.gen == activeGen.get() && op.reqToken == historyReqGen.get() && historyLoading) {
                    historyLoading = false; pendingLoadingHistory = false
                    historyAutoPaused = true; pendingHistoryAutoPaused = true; urgentPublish = true
                }
                is BufferOp.Resize -> if (actorMode == "stream") {
                    synchronized(bufferLock) { buffer.resize(op.cols, op.rows) }
                    outgoing.trySend(OutgoingOp.Frame(JSONObject().put("type", "resize").put("cols", op.cols).put("rows", op.rows).toString()))
                    bufferDirty = true
                }
                is BufferOp.WsEvent -> {
                    if (op.gen != activeGen.get()) return
                    when (val ev = op.event) {
                        is WsIncoming.Connected -> {
                            actorConnected = true; reconnectJob?.cancel()
                            pendingConnected = true; pendingStatus = "Live"; urgentPublish = true
                        }
                        is WsIncoming.Snapshot -> {
                            actorMode = ev.mode; currentMode = ev.mode
                            val wasReconnect = pendingReconnect; pendingReconnect = false
                            cancelHistoryWait(); consecutiveEmptyChunks = 0
                            historyAutoPaused = false; pendingHistoryAutoPaused = false
                            val hadLocalContent = if (ev.mode != "screen" && wasReconnect) synchronized(bufferLock) { buffer.hasContent() } else false
                            synchronized(bufferLock) {
                                when {
                                    ev.mode == "screen" -> { buffer.clearScreenPrepended(); buffer.replaceScreen(ev.data, startOffset = ev.historyStartOffset) }
                                    wasReconnect && hadLocalContent -> buffer.mergeReconnectSnapshot(ev.data, ev.cols, ev.rows, isDark)
                                    else -> buffer.setStreamSnapshot(ev.data, ev.cols, ev.rows, isDark)
                                }
                            }
                            if (ev.mode == "screen") {
                                hasLoadedScreenHistory = false; screenLiveStartOffset = ev.historyStartOffset
                                loadedScreenEndOffset = ev.historyStartOffset; oldestHistoryOffset = ev.historyStartOffset
                                hasMoreHistory = ev.hasMoreHistory && ev.historyStartOffset > 0L
                            } else if (!wasReconnect || !hasLoadedStreamHistory || !hadLocalContent || ev.historyStartOffset < oldestHistoryOffset) {
                                oldestHistoryOffset = ev.historyStartOffset; hasMoreHistory = ev.hasMoreHistory && ev.historyStartOffset > 0L
                                if (!hadLocalContent) hasLoadedStreamHistory = false
                            } else if (ev.historyStartOffset > oldestHistoryOffset && !ev.hasMoreHistory) {
                                oldestHistoryOffset = ev.historyStartOffset; hasMoreHistory = false
                            }
                            pendingHasMoreHistory = hasMoreHistory; pendingMode = ev.mode
                            ev.title.takeIf { it.isNotBlank() }?.let { pendingTitle = it }
                            pendingAlive = ev.alive; bufferDirty = true; urgentPublish = true
                            val vc = viewportCols; val vr = viewportRows
                            if (ev.mode == "stream" && (ev.cols != vc || ev.rows != vr)) {
                                synchronized(bufferLock) { buffer.resize(vc, vr) }
                                outgoing.trySend(OutgoingOp.Frame(JSONObject().put("type", "resize").put("cols", vc).put("rows", vr).toString()))
                            }
                        }
                        is WsIncoming.Output -> {
                            val osc = synchronized(bufferLock) { buffer.appendStream(ev.data, isDark) }
                            if (osc != null) pendingTitle = osc
                            bufferDirty = true
                        }
                        is WsIncoming.Screen -> {
                            actorMode = "screen"; currentMode = "screen"
                            fun resetScreenWindow(clearExisting: Boolean) {
                                if (clearExisting) { cancelHistoryWait(); buffer.clearScreenPrepended() }
                                hasLoadedScreenHistory = false; oldestHistoryOffset = ev.historyStartOffset
                                hasMoreHistory = ev.hasMoreHistory && ev.historyStartOffset > 0L; pendingHasMoreHistory = hasMoreHistory
                                screenLiveStartOffset = ev.historyStartOffset; loadedScreenEndOffset = ev.historyStartOffset
                                buffer.replaceScreen(ev.text, startOffset = ev.historyStartOffset)
                            }
                            synchronized(bufferLock) {
                                if (!hasLoadedScreenHistory && !historyLoading) resetScreenWindow(false)
                                else if (ev.historyStartOffset >= loadedScreenEndOffset) {
                                    val advance = (ev.historyStartOffset - loadedScreenEndOffset).toInt()
                                    val skipInOld = (loadedScreenEndOffset - screenLiveStartOffset).toInt().coerceAtLeast(0)
                                    val avail = (buffer.screenSnapshotCount() - skipInOld).coerceAtLeast(0)
                                    if (advance > 0 && advance > avail && !buffer.isHistoryFull("screen")) resetScreenWindow(true)
                                    else {
                                        if (advance > 0) loadedScreenEndOffset += buffer.promoteScreenHeadLines(skipInOld, advance, isDark)
                                        screenLiveStartOffset = ev.historyStartOffset; buffer.replaceScreen(ev.text, startOffset = ev.historyStartOffset)
                                    }
                                } else {
                                    val overlap = (loadedScreenEndOffset - ev.historyStartOffset).toInt().coerceAtLeast(0)
                                    val newLines = if (ev.text.isEmpty()) 0 else ev.text.count { it == '\n' } + 1
                                    val shouldReset = (hasLoadedScreenHistory || historyLoading) &&
                                        ev.historyStartOffset < loadedScreenEndOffset && newLines <= overlap
                                    if (shouldReset) {
                                        resetScreenWindow(true)
                                    } else {
                                        buffer.replaceScreen(ev.text, skipTopLines = overlap, startOffset = loadedScreenEndOffset)
                                        screenLiveStartOffset = loadedScreenEndOffset
                                    }
                                }
                            }
                            pendingMode = "screen"; ev.title.takeIf { it.isNotBlank() }?.let { pendingTitle = it }; bufferDirty = true
                        }
                        is WsIncoming.HistoryChunk -> {
                            val prevOffset = oldestHistoryOffset
                            if (ev.startOffset >= prevOffset && (ev.hasMore || !historyLoading || ev.data.isNotEmpty())) return
                            historyTimeoutJob?.cancel(); historyTimeoutJob = null; historyReqGen.incrementAndGet(); historyLoading = false
                            if (ev.startOffset >= prevOffset) {
                                consecutiveEmptyChunks = 0; hasMoreHistory = false; pendingHasMoreHistory = false
                                pendingLoadingHistory = false; urgentPublish = true; return
                            }
                            val trimmedData = if (ev.mode == "screen" && ev.endOffset > prevOffset) {
                                ev.data.split('\n').take((prevOffset - ev.startOffset).toInt()).joinToString("\n")
                            } else ev.data
                            val expectedScreen = if (ev.mode == "screen") (minOf(ev.endOffset, prevOffset) - ev.startOffset).toInt().coerceAtLeast(-1) else -1
                            val added = if (trimmedData.isNotEmpty()) synchronized(bufferLock) { buffer.prependHistory(trimmedData, ev.mode, isDark, expectedScreen) } else 0
                            oldestHistoryOffset = ev.startOffset
                            val full = synchronized(bufferLock) { buffer.isHistoryFull(ev.mode) }
                            hasMoreHistory = ev.hasMore && oldestHistoryOffset > 0L && !full; pendingHasMoreHistory = hasMoreHistory
                            if (added > 0) {
                                consecutiveEmptyChunks = 0; historyAutoPaused = false; pendingHistoryAutoPaused = false
                                if (ev.mode == "screen") {
                                    if (!hasLoadedScreenHistory && loadedScreenEndOffset < ev.endOffset) loadedScreenEndOffset = ev.endOffset
                                    hasLoadedScreenHistory = true
                                } else hasLoadedStreamHistory = true
                                batchPrependedDelta += added; batchPrependSeq = prependSeqGen.incrementAndGet()
                                pendingLoadingHistory = false; bufferDirty = true; urgentPublish = true
                            } else if (hasMoreHistory) {
                                consecutiveEmptyChunks++; pendingLoadingHistory = false; urgentPublish = true
                                if (consecutiveEmptyChunks >= 8) { historyAutoPaused = true; pendingHistoryAutoPaused = true }
                                else dispatchHistoryRequest()
                            } else { consecutiveEmptyChunks = 0; pendingLoadingHistory = false; urgentPublish = true }
                        }
                        is WsIncoming.Exited -> {
                            val suffix = ev.code?.let { " (code $it)" }.orEmpty()
                            pendingAlive = false; pendingStatus = "Exited$suffix"; pendingBanner = "Process exited$suffix"; urgentPublish = true
                        }
                        is WsIncoming.Error -> {
                            val wasLoading = historyLoading; cancelHistoryWait()
                            if (wasLoading) { historyAutoPaused = true; pendingHistoryAutoPaused = true }
                            pendingBanner = ev.message; urgentPublish = true
                        }
                        is WsIncoming.Disconnected -> {
                            actorConnected = false; cancelHistoryWait()
                            pendingConnected = false; pendingStatus = ev.reason; urgentPublish = true; reconnectGen = op.gen
                        }
                        is WsIncoming.Pong -> {}
                    }
                }
            }
        }

        while (true) {
            processOp(incoming.receive())
            while (true) { processOp(incoming.tryReceive().getOrNull() ?: break) }

            if (bufferDirty && !urgentPublish) {
                val deadlineNs = System.nanoTime() + 16_000_000L
                while (!urgentPublish) {
                    val remMs = (deadlineNs - System.nanoTime()) / 1_000_000L
                    if (remMs <= 0L) break
                    val next = withTimeoutOrNull(remMs) { incoming.receive() } ?: break
                    processOp(next)
                    while (true) { processOp(incoming.tryReceive().getOrNull() ?: break) }
                }
            }

            val hasMeta = pendingTitle != null || pendingMode != null || pendingConnected != null ||
                pendingStatus != null || pendingAlive != null || pendingBanner != null ||
                pendingHasMoreHistory != null || pendingLoadingHistory != null || pendingHistoryAutoPaused != null
            if (bufferDirty || pendingHiddenRender || hasMeta) {
                val canRenderSnap = uiVisible
                val shouldBuildSnap = canRenderSnap && (bufferDirty || pendingHiddenRender)
                if (!canRenderSnap && bufferDirty) pendingHiddenRender = true
                val renderDark = darkOverride ?: isDarkProvider()
                val snap = if (shouldBuildSnap) {
                    pendingHiddenRender = false
                    val delta = batchPrependedDelta; val seq = batchPrependSeq; batchPrependedDelta = 0
                    synchronized(bufferLock) { buffer.renderSnapshot(snapshotSeq.incrementAndGet(), renderDark, delta, seq) }
                } else null
                if (snap != null || hasMeta) {
                    val upd = TerminalUpdate(
                        snap, pendingTitle, pendingMode, pendingConnected, pendingStatus,
                        pendingAlive, pendingBanner, pendingHasMoreHistory, pendingLoadingHistory, pendingHistoryAutoPaused
                    )
                    val targetConn = actorConn; val targetSid = actorSessionId; val targetMode = actorMode
                    val rGen = reconnectGen; val updGen = activeGen.get()
                    bufferDirty = false; urgentPublish = false; darkOverride = null
                    pendingTitle = null; pendingMode = null; pendingConnected = null; pendingStatus = null
                    pendingAlive = null; pendingBanner = null; pendingHasMoreHistory = null
                    pendingLoadingHistory = null; pendingHistoryAutoPaused = null; reconnectGen = null

                    withContext(Dispatchers.Main.immediate) {
                        if (updGen != activeGen.get()) return@withContext
                        onUpdate(upd)
                        if (rGen != null && rGen == activeGen.get() && targetConn != null && targetSid != null && shouldAutoReconnect()) {
                            scheduleReconnect(targetConn, targetSid, targetMode)
                        }
                    }
                } else {
                    bufferDirty = false; urgentPublish = false; darkOverride = null
                }
            }
        }
    }

    private fun scheduleHistoryTimeout(gen: Long, reqToken: Long) {
        historyTimeoutJob?.cancel()
        historyTimeoutJob = scope.launch {
            delay(6000L)
            if (activeGen.get() == gen && historyReqGen.get() == reqToken) {
                incoming.trySend(BufferOp.HistoryTimeout(gen, reqToken))
            }
        }
    }

    private fun scheduleReconnect(conn: HostConnection, sid: String, mode: String) {
        reconnectJob?.cancel()
        reconnectJob = scope.launch {
            delay(1800)
            if (shouldAutoReconnect()) open(conn, sid, mode)
        }
    }
}
