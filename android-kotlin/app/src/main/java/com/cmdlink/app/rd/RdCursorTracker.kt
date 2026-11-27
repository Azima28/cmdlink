package com.cmdlink.app.rd

import android.os.SystemClock
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

internal class RdCursorTracker(
    private val scope: CoroutineScope,
    private val getActiveMonitor: () -> Int,
    private val onSendInput: (ByteArray) -> Unit,
    private val onFirstHostCursor: ((Int, Int) -> Unit)? = null
) {
    private val _cursorState = MutableStateFlow(CursorOverlayState())
    val cursorState: StateFlow<CursorOverlayState> = _cursorState.asStateFlow()

    private val shapeLock = Any()
    private val shapeCache = object : LinkedHashMap<Int, CursorShapeData>(32, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<Int, CursorShapeData>?): Boolean = size > 24
    }

    private val moveLock = Any()
    private var pendingMoveX = -1
    private var pendingMoveY = -1
    private var pendingMoveMon = 0
    private var lastMoveSentNs = 0L
    private var moveFlushScheduled = false
    @Volatile private var lastLocalMoveMs = 0L

    fun currentPosition(): Pair<Int, Int> {
        val cur = _cursorState.value
        return cur.x to cur.y
    }

    fun clearPendingMoves() {
        synchronized(moveLock) { pendingMoveX = -1; pendingMoveY = -1; moveFlushScheduled = false }
    }

    fun reset() {
        clearPendingMoves()
        synchronized(shapeLock) { shapeCache.clear() }
        _cursorState.value = CursorOverlayState()
    }

    fun seedInitialPositionIfUnset(normX: Int, normY: Int) {
        val cur = _cursorState.value
        if (cur.hasHostCursor || cur.visible) return
        _cursorState.value = cur.copy(
            x = normX.coerceIn(0, 65535),
            y = normY.coerceIn(0, 65535)
        )
    }

    fun moveRelative(dxNorm: Int, dyNorm: Int) {
        val cur = _cursorState.value
        val nx = (cur.x + dxNorm).coerceIn(0, 65535)
        val ny = (cur.y + dyNorm).coerceIn(0, 65535)
        lastLocalMoveMs = SystemClock.uptimeMillis()
        _cursorState.value = cur.copy(x = nx, y = ny, visible = true, hasHostCursor = true)
        queueMouseMove(getActiveMonitor(), nx, ny)
    }

    fun moveAbsolute(normX: Int, normY: Int) {
        val nx = normX.coerceIn(0, 65535)
        val ny = normY.coerceIn(0, 65535)
        lastLocalMoveMs = SystemClock.uptimeMillis()
        _cursorState.value = _cursorState.value.copy(x = nx, y = ny, visible = true, hasHostCursor = true)
        queueMouseMove(getActiveMonitor(), nx, ny)
    }

    fun snapPosition(normX: Int, normY: Int): Pair<Int, Int> {
        val nx = normX.coerceIn(0, 65535)
        val ny = normY.coerceIn(0, 65535)
        _cursorState.value = _cursorState.value.copy(x = nx, y = ny, visible = true, hasHostCursor = true)
        return nx to ny
    }

    fun flushPendingMoveNow() {
        var mx = -1
        var my = -1
        var mon = 0
        synchronized(moveLock) {
            moveFlushScheduled = false
            if (pendingMoveX >= 0) {
                mx = pendingMoveX
                my = pendingMoveY
                mon = pendingMoveMon
                pendingMoveX = -1
                lastMoveSentNs = System.nanoTime()
            }
        }
        if (mx >= 0) onSendInput(RdProtocol.encodeMouseMove(mon, mx, my))
    }

    fun handleCursorShape(shape: CursorShapeData) {
        val key = shape.shapeId and 0x3FFF_FFFF
        synchronized(shapeLock) { shapeCache[key] = shape }
        val cur = _cursorState.value
        if ((cur.shapeId and 0x3FFF_FFFF) == key) {
            _cursorState.value = cur.copy(hotX = shape.hotX, hotY = shape.hotY, bitmap = shape.bitmap)
        }
    }

    fun handleCursorMove(ev: RdProtocol.CursorMoveEvent) {
        val key = ev.shapeId and 0x3FFF_FFFF
        val cached = synchronized(shapeLock) { shapeCache[key] }
        val cur = _cursorState.value
        val wasFirstHostCursor = !cur.hasHostCursor
        val recent = (SystemClock.uptimeMillis() - lastLocalMoveMs) < 90L
        val nextX = if (recent) cur.x else ev.x
        val nextY = if (recent) cur.y else ev.y
        _cursorState.value = cur.copy(
            x = nextX,
            y = nextY,
            visible = ev.visible,
            shapeId = ev.shapeId,
            hotX = cached?.hotX ?: if (!ev.mask30Only) ev.hotX else cur.hotX,
            hotY = cached?.hotY ?: if (!ev.mask30Only) ev.hotY else cur.hotY,
            bitmap = if (ev.shapeId == 0) null else cached?.bitmap,
            hasHostCursor = true
        )
        if (wasFirstHostCursor && ev.visible) {
            onFirstHostCursor?.invoke(nextX, nextY)
        }
    }

    private fun queueMouseMove(monitor: Int, nx: Int, ny: Int) {
        val nowNs = System.nanoTime()
        var dispatchNow = false
        var scheduleDelayMs = 0L
        synchronized(moveLock) {
            if (nowNs - lastMoveSentNs >= MOVE_INTERVAL_NS) {
                lastMoveSentNs = nowNs
                pendingMoveX = -1
                dispatchNow = true
            } else {
                pendingMoveX = nx
                pendingMoveY = ny
                pendingMoveMon = monitor
                if (!moveFlushScheduled) {
                    moveFlushScheduled = true
                    scheduleDelayMs = ((MOVE_INTERVAL_NS - (nowNs - lastMoveSentNs)) / 1_000_000L).coerceIn(1L, 9L)
                }
            }
        }
        if (dispatchNow) onSendInput(RdProtocol.encodeMouseMove(monitor, nx, ny))
        else if (scheduleDelayMs > 0L) scope.launch(Dispatchers.IO) { delay(scheduleDelayMs); flushPendingMoveNow() }
    }

    companion object {
        private const val MOVE_INTERVAL_NS = 8_333_333L
    }
}
