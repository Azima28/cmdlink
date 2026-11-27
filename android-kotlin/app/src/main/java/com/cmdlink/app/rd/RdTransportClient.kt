package com.cmdlink.app.rd

import android.os.Build
import com.cmdlink.app.data.HostConnection
import com.cmdlink.app.data.HttpPool
import com.cmdlink.app.data.IrohBridge
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import java.net.URLEncoder
import java.util.concurrent.atomic.AtomicLong

internal class RdTransportClient(
    private val scope: CoroutineScope,
    private val decoder: RdVideoDecoder,
    private val audioPlayer: RdAudioPlayer,
    private val cursorTracker: RdCursorTracker,
    private val getState: () -> RdUiState,
    private val updateState: ((RdUiState) -> RdUiState) -> Unit,
    private val onConnectedReady: () -> Unit,
    private val onEnsureAudio: () -> Unit,
    private val onCtrlJson: (String) -> Unit
) {
    private sealed class Outgoing(val gen: Long) {
        class Ctrl(gen: Long, val json: String) : Outgoing(gen)
        class Input(gen: Long, val packet: ByteArray) : Outgoing(gen)
    }

    private val outgoing = Channel<Outgoing>(Channel.UNLIMITED)
    private val sessionGen = AtomicLong(0L)
    @Volatile var irohHandle: Long = -1L
        private set
    @Volatile var ws: WebSocket? = null
        private set
    @Volatile private var wsReady = false
    private var connectJob: Job? = null
    private var irohPollJob: Job? = null

    init {
        decoder.onStreamClosed = {
            val closedHandle = irohHandle
            if (IrohBridge.isValidRdHandle(closedHandle)) {
                scope.launch(Dispatchers.IO) {
                    if (irohHandle == closedHandle) {
                        drainPendingIrohCtrl(closedHandle)
                        val reason = IrohBridge.lastError().ifBlank { "Stream closed by host" }
                        closeTransportOnly()
                        updateState { it.copy(connected = false, connecting = false, consentPending = false, error = reason) }
                    }
                }
            }
        }
        scope.launch(Dispatchers.IO) {
            for (item in outgoing) {
                if (item.gen != sessionGen.get()) continue
                val h = irohHandle
                val sock = ws
                when (item) {
                    is Outgoing.Ctrl -> {
                        if (item.gen != sessionGen.get()) continue
                        if (IrohBridge.isValidRdHandle(h)) IrohBridge.rdSendCtrl(h, item.json)
                        else if (wsReady) sock?.send(ByteString.of(*RdProtocol.encodeCtrlJsonFrame(item.json)))
                    }
                    is Outgoing.Input -> {
                        if (item.gen != sessionGen.get()) continue
                        if (IrohBridge.isValidRdHandle(h)) IrohBridge.rdSendInput(h, item.packet)
                        else if (wsReady) sock?.send(ByteString.of(*item.packet))
                    }
                }
            }
        }
    }

    fun hasActiveTransport(): Boolean = IrohBridge.isValidRdHandle(irohHandle) || ws != null

    fun drainOutgoing() {
        while (outgoing.tryReceive().isSuccess) {
            // discard stale queued control or input packets
        }
    }

    fun connect(conn: HostConnection) {
        closeTransportOnly()
        val gen = sessionGen.incrementAndGet()
        connectJob = scope.launch(Dispatchers.IO) {
            if (conn.activeRoute == "iroh" && conn.irohNodeId.isNotBlank() && IrohBridge.isAvailable) {
                val label = Build.MODEL?.takeIf { it.isNotBlank() } ?: "Android"
                val handle = IrohBridge.rdConnect(conn.irohNodeId, conn.irohRelayUrl, conn.pin, label)
                if (gen != sessionGen.get()) { IrohBridge.rdClose(handle); return@launch }
                if (IrohBridge.isValidRdHandle(handle)) {
                    decoder.resetRing()
                    if (IrohBridge.rdAttachRing(handle, decoder.ringBuffer)) {
                        drainOutgoing()
                        irohHandle = handle
                        decoder.attachIrohHandle(handle)
                        updateState { it.copy(connected = true, connecting = false, error = null, activePath = "iroh") }
                        onConnectedReady()
                        startIrohPollLoop(gen, handle)
                        return@launch
                    }
                    IrohBridge.rdClose(handle)
                }
                if (conn.irohLocalPort <= 0) {
                    val errMsg = IrohBridge.lastError().ifBlank { "Unable to establish Iroh cmdlink/2 stream." }
                    updateState { it.copy(connected = false, connecting = false, error = errMsg) }
                    return@launch
                }
            }
            openWebSocketTransport(conn, gen)
        }
    }

    fun closeTransportOnly() {
        sessionGen.incrementAndGet()
        drainOutgoing()
        audioPlayer.stop()
        connectJob?.cancel(); connectJob = null
        irohPollJob?.cancel(); irohPollJob = null
        cursorTracker.clearPendingMoves()
        val oldHandle = irohHandle; irohHandle = -1L
        if (IrohBridge.isValidRdHandle(oldHandle)) IrohBridge.rdClose(oldHandle)
        decoder.detachIrohHandle()
        wsReady = false
        val oldWs = ws; ws = null
        try { oldWs?.close(1000, "Close") } catch (_: Exception) {}
    }

    fun sendCtrl(json: String) { outgoing.trySend(Outgoing.Ctrl(sessionGen.get(), json)) }
    fun sendInput(packet: ByteArray) { outgoing.trySend(Outgoing.Input(sessionGen.get(), packet)) }

    private fun openWebSocketTransport(conn: HostConnection, gen: Long) {
        val encToken = URLEncoder.encode(conn.pin, "UTF-8").replace("+", "%20")
        val req = Request.Builder().url("${conn.baseWsUrl}/ws-rd?token=$encToken")
            .header("Authorization", "Bearer ${conn.pin}").build()
        ws = HttpPool.wsClient.newWebSocket(req, object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                if (gen != sessionGen.get()) { webSocket.close(1000, "Stale"); return }
                drainOutgoing()
                wsReady = true
                decoder.onStreamResumed()
                updateState { it.copy(connected = true, connecting = false, error = null, activePath = conn.activeRoute) }
                onConnectedReady()
            }

            override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
                if (gen != sessionGen.get()) return
                val raw = bytes.toByteArray()
                val hdr = RdProtocol.decodeHeader(raw) ?: return
                when (hdr.msgType) {
                    RdProtocol.MSG_VIDEO_FRAME -> decoder.pushDirectFrame(raw, RdProtocol.HEADER_BYTES, hdr.payloadLen, hdr.fieldA, hdr.fieldB, hdr.flags)
                    RdProtocol.MSG_CURSOR_MOVE -> cursorTracker.handleCursorMove(RdProtocol.decodeCursorMove(hdr))
                    RdProtocol.MSG_CURSOR_SHAPE -> RdProtocol.decodeCursorShape(raw, hdr)?.let(cursorTracker::handleCursorShape)
                    RdProtocol.MSG_AUDIO_FRAME -> audioPlayer.pushDirectPacket(raw)
                    RdProtocol.MSG_CTRL_JSON -> onCtrlJson(String(raw, RdProtocol.HEADER_BYTES, hdr.payloadLen, Charsets.UTF_8))
                }
            }

            override fun onMessage(webSocket: WebSocket, text: String) {
                if (gen == sessionGen.get()) onCtrlJson(text)
            }

            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                if (gen == sessionGen.get()) {
                    if (ws === webSocket) { wsReady = false; ws = null }
                    audioPlayer.stop()
                    updateState { it.copy(connected = false, connecting = false, consentPending = false, error = reason.ifBlank { "Stream closed" }) }
                }
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                if (gen == sessionGen.get()) {
                    if (ws === webSocket) { wsReady = false; ws = null }
                    audioPlayer.stop()
                    val msg = response?.let { "HTTP ${it.code}: ${it.message}" } ?: (t.localizedMessage ?: "Stream connection lost")
                    updateState { it.copy(connected = false, connecting = false, consentPending = false, error = msg) }
                }
            }
        })
    }

    private fun drainPendingIrohCtrl(handle: Long) {
        if (!IrohBridge.isValidRdHandle(handle)) return
        for (i in 0 until 32) {
            val raw = IrohBridge.rdPollCtrl(handle)
            if (raw.isBlank()) break
            raw.lineSequence().filter { it.isNotBlank() }.forEach(onCtrlJson)
        }
    }

    private fun startIrohPollLoop(gen: Long, handle: Long) {
        irohPollJob?.cancel()
        irohPollJob = scope.launch(Dispatchers.IO) {
            while (isActive && gen == sessionGen.get() && irohHandle == handle) {
                for (i in 0 until 16) {
                    val raw = IrohBridge.rdPollCtrl(handle)
                    if (raw.isBlank()) break
                    raw.lineSequence().filter { it.isNotBlank() }.forEach(onCtrlJson)
                }
                for (i in 0 until 8) {
                    val shapeBytes = IrohBridge.rdPollCursorShape(handle) ?: break
                    RdProtocol.decodeCursorShape(shapeBytes)?.let(cursorTracker::handleCursorShape)
                }
                var latestMove: RdProtocol.CursorMoveEvent? = null
                for (i in 0 until 16) {
                    val packed = IrohBridge.rdPollCursorMove(handle)
                    if (packed < 0L) break
                    latestMove = RdProtocol.unpackJniCursorMove(packed)
                }
                latestMove?.let(cursorTracker::handleCursorMove)
                delay(if (getState().isPaused) 60L else 8L)
            }
        }
    }
}
