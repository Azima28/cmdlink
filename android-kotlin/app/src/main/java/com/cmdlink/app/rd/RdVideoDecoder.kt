package com.cmdlink.app.rd

import android.media.MediaCodec
import android.media.MediaFormat
import android.os.Handler
import android.os.HandlerThread
import android.os.Message
import android.os.Process
import android.os.SystemClock
import android.view.Surface
import com.cmdlink.app.data.IrohBridge
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong

class RdVideoDecoder {
    private data class CodecProfileKey(val mime: String, val isPortrait: Boolean)

    private data class QueuedFrame(
        val packet: ByteArray,
        val payloadOffset: Int,
        val payloadLen: Int,
        val width: Int,
        val height: Int,
        val flags: Int
    )

    val ringBuffer: ByteBuffer = ByteBuffer.allocateDirect(IrohBridge.RD_RING_BYTES).order(ByteOrder.LITTLE_ENDIAN)
    private val ringReadView: ByteBuffer = ringBuffer.duplicate().order(ByteOrder.LITTLE_ENDIAN)
    private val ringFence = AtomicInteger(0)
    private val queueLock = Any()
    private val directQueue = ArrayDeque<QueuedFrame>(24)

    @Volatile var onRequestPli: (() -> Unit)? = null
    @Volatile var onVideoResolutionChanged: ((Int, Int) -> Unit)? = null
    @Volatile var onFrameReceived: (() -> Unit)? = null
    @Volatile var onStreamClosed: (() -> Unit)? = null
    @Volatile var emaDecodeMs: Float = 0f
        private set
    @Volatile var droppedFrames: Int = 0
        private set
    @Volatile var queueDepth: Int = 0
        private set

    private val released = AtomicBoolean(false)
    private val decodeThread = HandlerThread("CmdLinkRdDecode", Process.THREAD_PRIORITY_URGENT_DISPLAY).apply { start() }
    private val handler: Handler = object : Handler(decodeThread.looper) {
        override fun handleMessage(msg: Message) {
            when (msg.what) {
                MSG_DRAIN_RING -> drainRingOnThread(msg.obj as? CountDownLatch)
                MSG_DRAIN_QUEUE -> drainQueueOnThread()
                MSG_ATTACH_SURFACE -> handleAttachSurface(msg.obj as Surface)
                MSG_DETACH_SURFACE -> {
                    @Suppress("UNCHECKED_CAST")
                    val p = msg.obj as Pair<Surface, CountDownLatch>
                    handleDetachSurface(p.first, p.second)
                }
                MSG_RESET_STREAM -> {
                    waitingForIdr = true
                    if (msg.arg1 != 0) enqueueTimesNs.clear()
                    if (msg.arg2 != 0) {
                        lastPliMs = 0L
                        if (codec == null) requestPliThrottled()
                    }
                }
                MSG_RESET_RING -> { resetRingOnThread(); (msg.obj as? CountDownLatch)?.countDown() }
                MSG_RELEASE -> {
                    releaseCodecOnThread()
                    blacklistedHwCodecs.clear()
                    consecutiveRuntimeErrors = 0
                    activeProfileKey = null
                    (msg.obj as CountDownLatch).countDown()
                }
            }
        }
    }

    private var waitThread: Thread? = null
    @Volatile private var waitRunning = false
    private val attachGen = AtomicLong(0L)
    private var codec: MediaCodec? = null
    private var activeCodecName: String = ""
    private var activeCodecIsSoftware: Boolean = false
    private var activeProfileKey: CodecProfileKey? = null
    private val blacklistedHwCodecs = HashSet<String>()
    private var consecutiveRuntimeErrors = 0
    private var codecMime: String = MediaFormat.MIMETYPE_VIDEO_AVC
    private var configuredW = 0
    private var configuredH = 0
    private var configuredMaxW = 0
    private var configuredMaxH = 0
    private var activeSurface: Surface? = null
    private var waitingForIdr = true
    private var localReadSeq = 0
    private var rustDropped = 0
    private var localDropped = 0
    @Volatile private var lastPliMs = 0L
    private var ptsCounterUs = 1000L
    private var reportedW = 0
    private var reportedH = 0
    private var lastInputW = 0
    private var lastInputH = 0
    private val bufferInfo = MediaCodec.BufferInfo()
    private val enqueueTimesNs = HashMap<Long, Long>(64)

    init { resetRing() }

    fun resetRing() {
        if (released.get()) return
        if (Thread.currentThread() === decodeThread) {
            resetRingOnThread()
            return
        }
        val latch = CountDownLatch(1)
        if (handler.sendMessage(handler.obtainMessage(MSG_RESET_RING, latch))) {
            try { latch.await(300, TimeUnit.MILLISECONDS) } catch (_: InterruptedException) {}
        }
    }

    private fun resetRingOnThread() {
        for (i in 0 until IrohBridge.RD_RING_DATA_OFFSET step 4) ringBuffer.putInt(i, 0)
        ringBuffer.putInt(0, IrohBridge.RD_RING_MAGIC)
        ringBuffer.putInt(4, IrohBridge.RD_RING_SLOT_COUNT)
        ringFence.compareAndSet(0, 0)
        localReadSeq = 0
        rustDropped = 0
        reportedW = 0
        reportedH = 0
        lastInputW = 0
        lastInputH = 0
        waitingForIdr = true
        enqueueTimesNs.clear()
        blacklistedHwCodecs.clear()
        consecutiveRuntimeErrors = 0
        activeProfileKey = null
    }

    fun attachIrohHandle(handle: Long) {
        detachIrohHandle()
        if (!IrohBridge.isValidRdHandle(handle) || released.get()) return
        val myGen = attachGen.incrementAndGet()
        waitRunning = true
        waitThread = Thread({
            Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_DISPLAY)
            while (waitRunning && !released.get() && attachGen.get() == myGen) {
                val res = IrohBridge.rdWaitFrame(handle, 60)
                if (!waitRunning || released.get() || attachGen.get() != myGen) break
                when {
                    res > 0 -> {
                        val latch = CountDownLatch(1)
                        if (handler.sendMessage(handler.obtainMessage(MSG_DRAIN_RING, latch))) {
                            try { latch.await(150, TimeUnit.MILLISECONDS) } catch (_: InterruptedException) { break }
                        } else break
                    }
                    res == -2 -> {
                        if (waitRunning && attachGen.get() == myGen) onStreamClosed?.invoke()
                        break
                    }
                    res < 0 -> SystemClock.sleep(15)
                }
            }
        }, "CmdLinkRdRingWait").apply { isDaemon = true; start() }
    }

    fun detachIrohHandle() {
        attachGen.incrementAndGet()
        waitRunning = false
        val th = waitThread
        waitThread = null
        if (th != null) {
            th.interrupt()
            if (Thread.currentThread() !== th) {
                try { th.join(250) } catch (_: InterruptedException) {}
            }
        }
    }

    fun attachSurface(surface: Surface) {
        if (!released.get()) handler.sendMessage(handler.obtainMessage(MSG_ATTACH_SURFACE, surface))
    }

    fun detachSurfaceBlocking(surface: Surface) {
        if (released.get()) return
        val latch = CountDownLatch(1)
        if (handler.sendMessage(handler.obtainMessage(MSG_DETACH_SURFACE, surface to latch))) {
            try { latch.await(250, TimeUnit.MILLISECONDS) } catch (_: InterruptedException) {}
        }
    }

    fun onStreamPaused() {
        synchronized(queueLock) { directQueue.clear(); queueDepth = 0 }
        if (!released.get()) handler.sendMessage(handler.obtainMessage(MSG_RESET_STREAM, 1, 0))
    }

    fun onStreamResumed() {
        if (!released.get()) handler.sendMessage(handler.obtainMessage(MSG_RESET_STREAM, 1, 1))
    }

    fun pushDirectFrame(packet: ByteArray, payloadOffset: Int, payloadLen: Int, width: Int, height: Int, flags: Int) {
        if (released.get() || payloadLen <= 0 || payloadOffset < 0 || payloadOffset + payloadLen > packet.size) return
        val isIdr = (flags and RdProtocol.FLAG_IDR) != 0
        var droppedNow = 0
        synchronized(queueLock) {
            if (isIdr && directQueue.isNotEmpty()) {
                droppedNow = directQueue.size; directQueue.clear()
            } else if (directQueue.size >= 24) {
                droppedNow = directQueue.size; directQueue.clear(); requestPliThrottled()
            }
            directQueue.addLast(QueuedFrame(packet, payloadOffset, payloadLen, width, height, flags))
            queueDepth = directQueue.size
        }
        if (droppedNow > 0) { localDropped += droppedNow; droppedFrames = rustDropped + localDropped }
        if (!handler.hasMessages(MSG_DRAIN_QUEUE)) handler.sendEmptyMessage(MSG_DRAIN_QUEUE)
    }

    fun release() {
        if (!released.compareAndSet(false, true)) return
        detachIrohHandle()
        synchronized(queueLock) { directQueue.clear(); queueDepth = 0 }
        val latch = CountDownLatch(1)
        if (handler.sendMessage(handler.obtainMessage(MSG_RELEASE, latch))) {
            try { latch.await(400, TimeUnit.MILLISECONDS) } catch (_: InterruptedException) {}
        }
        decodeThread.quitSafely()
    }

    private fun handleAttachSurface(surface: Surface) {
        if (activeSurface === surface && surface.isValid) {
            if (codec != null) return
            waitingForIdr = true
            lastPliMs = 0L
            requestPliThrottled()
            return
        }
        activeSurface = surface
        if (!surface.isValid) return
        val activeCodec = codec
        if (activeCodec != null) {
            try {
                activeCodec.setOutputSurface(surface)
                lastPliMs = 0L
                requestPliThrottled()
                return
            } catch (_: Throwable) {
                releaseCodecOnThread()
            }
        }
        waitingForIdr = true
        lastPliMs = 0L
        requestPliThrottled()
    }

    private fun handleDetachSurface(surface: Surface, latch: CountDownLatch) {
        try {
            if (activeSurface === surface) {
                activeSurface = null
                releaseCodecOnThread()
                waitingForIdr = true
            }
        } finally {
            latch.countDown()
        }
    }

    private fun drainRingOnThread(latch: CountDownLatch?) {
        try {
            if (ringBuffer.getInt(0) != IrohBridge.RD_RING_MAGIC) return
            while (!released.get()) {
                val writeSeq = ringBuffer.getInt(8)
                ringFence.compareAndSet(0, 0)
                rustDropped = ringBuffer.getInt(16).coerceAtLeast(0)
                val pending = writeSeq - localReadSeq
                if (pending <= 0) break
                if (pending > IrohBridge.RD_RING_SLOT_COUNT) {
                    localDropped += pending - IrohBridge.RD_RING_SLOT_COUNT
                    localReadSeq = writeSeq - IrohBridge.RD_RING_SLOT_COUNT
                    ringBuffer.putInt(12, localReadSeq)
                    ringFence.compareAndSet(0, 0)
                    waitingForIdr = true
                    requestPliThrottled()
                }
                while ((writeSeq - localReadSeq) > 0) {
                    val slotOff = 64 + (localReadSeq and 31) * 32
                    val slotState = ringBuffer.getInt(slotOff + 28)
                    ringFence.compareAndSet(0, 0)
                    if (slotState != 1) {
                        localReadSeq++
                        ringBuffer.putInt(12, localReadSeq)
                        ringFence.compareAndSet(0, 0)
                        waitingForIdr = true
                        requestPliThrottled()
                        continue
                    }
                    ringBuffer.putInt(slotOff + 28, 2)
                    val payloadOff = ringBuffer.getInt(slotOff)
                    val payloadLen = ringBuffer.getInt(slotOff + 4)
                    val w = ringBuffer.getInt(slotOff + 8)
                    val h = ringBuffer.getInt(slotOff + 12)
                    val flags = ringBuffer.getInt(slotOff + 16)
                    if (payloadOff >= IrohBridge.RD_RING_DATA_OFFSET && payloadLen > 0 && payloadOff + payloadLen <= IrohBridge.RD_RING_BYTES) {
                        feedFrame(w, h, flags, payloadLen) { dst ->
                            ringReadView.clear()
                            ringReadView.position(payloadOff)
                            ringReadView.limit(payloadOff + payloadLen)
                            dst.put(ringReadView)
                        }
                    }
                    ringBuffer.putInt(slotOff + 28, 0)
                    ringFence.compareAndSet(0, 0)
                    localReadSeq++
                    ringBuffer.putInt(12, localReadSeq)
                    ringFence.compareAndSet(0, 0)
                }
                queueDepth = (ringBuffer.getInt(8) - localReadSeq).coerceAtLeast(0)
            }
            droppedFrames = rustDropped + localDropped
        } finally {
            latch?.countDown()
        }
    }

    private fun drainQueueOnThread() {
        while (true) {
            val f = synchronized(queueLock) { directQueue.removeFirstOrNull().also { queueDepth = directQueue.size } } ?: break
            feedFrame(f.width, f.height, f.flags, f.payloadLen) { dst -> dst.put(f.packet, f.payloadOffset, f.payloadLen) }
        }
    }

    private fun feedFrame(width: Int, height: Int, flags: Int, payloadLen: Int, copyInto: (ByteBuffer) -> Unit) {
        onFrameReceived?.invoke()
        val surf = activeSurface
        if (surf == null || !surf.isValid) { waitingForIdr = true; return }
        val mime = if ((flags and RdProtocol.FLAG_HEVC) != 0) MediaFormat.MIMETYPE_VIDEO_HEVC else MediaFormat.MIMETYPE_VIDEO_AVC
        val isIdr = (flags and RdProtocol.FLAG_IDR) != 0
        if (waitingForIdr && !isIdr) {
            localDropped++; droppedFrames = rustDropped + localDropped; requestPliThrottled(); return
        }
        val isPortrait = if (width > 0 && height > 0) height > width else (configuredH > configuredW)
        val profileKey = CodecProfileKey(mime, isPortrait)
        if (activeProfileKey != null && activeProfileKey != profileKey) {
            blacklistedHwCodecs.clear()
            consecutiveRuntimeErrors = 0
        }
        activeProfileKey = profileKey

        for (attempt in 0..1) {
            val prevW = if (lastInputW > 0) lastInputW else configuredW
            val prevH = if (lastInputH > 0) lastInputH else configuredH
            val orientationFlipped = width > 0 && height > 0 && prevW > 0 && prevH > 0 &&
                ((height > width) != (prevH > prevW))
            val exceedsMax = (width > 0 && width > configuredMaxW) || (height > 0 && height > configuredMaxH)
            if (codec == null || codecMime != mime || exceedsMax || orientationFlipped) {
                if (!isIdr) {
                    waitingForIdr = true
                    localDropped++; droppedFrames = rustDropped + localDropped; requestPliThrottled(); return
                }
                releaseCodecOnThread()
                val preferSw = blacklistedHwCodecs.isNotEmpty() || consecutiveRuntimeErrors > 0
                val configured = RdCodecHelper.configure(
                    mime, width, height, surf,
                    preferSoftware = preferSw,
                    excludedCodecNames = blacklistedHwCodecs
                )
                if (configured == null) {
                    waitingForIdr = true
                    localDropped++; droppedFrames = rustDropped + localDropped; requestPliThrottled(); return
                }
                codec = configured.codec
                activeCodecName = configured.codecName
                activeCodecIsSoftware = configured.isSoftware
                codecMime = mime
                configuredW = width
                configuredH = height
                configuredMaxW = configured.maxW
                configuredMaxH = configured.maxH
            }
            val activeCodec = codec ?: return
            try {
                drainOutputsOnThread(activeCodec)
                var inIdx = activeCodec.dequeueInputBuffer(8_000L)
                if (inIdx < 0) { drainOutputsOnThread(activeCodec); inIdx = activeCodec.dequeueInputBuffer(10_000L) }
                if (inIdx < 0) {
                    localDropped++; droppedFrames = rustDropped + localDropped
                    if (!isIdr) waitingForIdr = true; requestPliThrottled(); return
                }
                val inBuf = activeCodec.getInputBuffer(inIdx)
                if (inBuf == null || payloadLen > inBuf.capacity()) {
                    activeCodec.queueInputBuffer(inIdx, 0, 0, 0L, 0)
                    localDropped++; waitingForIdr = true; requestPliThrottled(); return
                }
                inBuf.clear(); copyInto(inBuf)
                val ptsUs = ptsCounterUs; ptsCounterUs += 1000L
                if (enqueueTimesNs.size > 64) enqueueTimesNs.clear()
                enqueueTimesNs[ptsUs] = System.nanoTime()
                if (width > 0 && height > 0) { lastInputW = width; lastInputH = height }
                activeCodec.queueInputBuffer(inIdx, 0, payloadLen, ptsUs, if (isIdr) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0)
                waitingForIdr = false
                drainOutputsOnThread(activeCodec)
                return
            } catch (_: Throwable) {
                val failedName = activeCodecName
                val wasSoftware = activeCodecIsSoftware
                releaseCodecOnThread()
                consecutiveRuntimeErrors++
                if (!wasSoftware && failedName.isNotEmpty()) {
                    blacklistedHwCodecs.add(failedName)
                }
                if (attempt == 0 && !wasSoftware && isIdr && surf.isValid) {
                    continue
                }
                waitingForIdr = true
                localDropped++; droppedFrames = rustDropped + localDropped
                lastPliMs = 0L
                requestPliThrottled()
                return
            }
        }
    }

    private fun drainOutputsOnThread(activeCodec: MediaCodec) {
        while (true) {
            val outIdx = activeCodec.dequeueOutputBuffer(bufferInfo, 0L)
            when {
                outIdx >= 0 -> {
                    val enqNs = enqueueTimesNs.remove(bufferInfo.presentationTimeUs)
                    if (enqNs != null && bufferInfo.size > 0) {
                        val ms = ((System.nanoTime() - enqNs) / 1_000_000f).coerceIn(0.1f, 250f)
                        emaDecodeMs = if (emaDecodeMs == 0f) ms else (emaDecodeMs * 0.8f + ms * 0.2f)
                        consecutiveRuntimeErrors = 0
                    }
                    if ((reportedW <= 0 || reportedH <= 0) && bufferInfo.size > 0) {
                        reportOutputFormatDimensions(activeCodec)
                    }
                    activeCodec.releaseOutputBuffer(outIdx, bufferInfo.size > 0)
                }
                outIdx == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
                    reportOutputFormatDimensions(activeCodec)
                }
                else -> break
            }
        }
    }

    private fun reportOutputFormatDimensions(activeCodec: MediaCodec) {
        val fmt = try { activeCodec.outputFormat } catch (_: Throwable) { return }
        val fw = RdCodecHelper.formatDim(fmt, MediaFormat.KEY_WIDTH, lastInputW)
        val fh = RdCodecHelper.formatDim(fmt, MediaFormat.KEY_HEIGHT, lastInputH)
        if (fw > 0 && fh > 0 && (fw != reportedW || fh != reportedH)) {
            reportedW = fw
            reportedH = fh
            onVideoResolutionChanged?.invoke(fw, fh)
        }
    }

    private fun releaseCodecOnThread() {
        reportedW = 0
        reportedH = 0
        val c = codec ?: return
        codec = null
        activeCodecName = ""
        activeCodecIsSoftware = false
        configuredW = 0
        configuredH = 0
        configuredMaxW = 0
        configuredMaxH = 0
        lastInputW = 0
        lastInputH = 0
        enqueueTimesNs.clear()
        RdCodecHelper.releaseQuietly(c)
    }

    private fun requestPliThrottled() {
        val now = SystemClock.uptimeMillis()
        if (now - lastPliMs >= 350L) { lastPliMs = now; onRequestPli?.invoke() }
    }

    companion object {
        private const val MSG_DRAIN_RING = 1
        private const val MSG_DRAIN_QUEUE = 2
        private const val MSG_ATTACH_SURFACE = 3
        private const val MSG_DETACH_SURFACE = 4
        private const val MSG_RESET_STREAM = 5
        private const val MSG_RESET_RING = 6
        private const val MSG_RELEASE = 7
    }
}
