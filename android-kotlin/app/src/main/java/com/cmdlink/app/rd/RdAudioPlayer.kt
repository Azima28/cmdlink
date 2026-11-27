package com.cmdlink.app.rd

import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.os.Process
import android.os.SystemClock
import com.cmdlink.app.data.IrohBridge
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong

class RdAudioPlayer {
    private val directQueue = ArrayBlockingQueue<ByteArray>(DIRECT_QUEUE_CAP)
    private val lifecycleLock = Any()
    private val running = AtomicBoolean(false)
    private val sessionGen = AtomicLong(0L)
    @Volatile private var activeModeIroh = false
    @Volatile private var activeHandle = -1L
    private var workerThread: Thread? = null
    private var pcmBuf = ShortArray(DEFAULT_PCM_SHORTS)

    fun startIroh(handle: Long) {
        if (!IrohBridge.isValidRdHandle(handle)) { stop(); return }
        synchronized(lifecycleLock) {
            if (running.get() && activeModeIroh && activeHandle == handle && workerThread?.isAlive == true) return
            startWorkerLocked(irohMode = true, handle = handle)
        }
    }

    fun startDirect() {
        synchronized(lifecycleLock) {
            if (running.get() && !activeModeIroh && workerThread?.isAlive == true) return
            startWorkerLocked(irohMode = false, handle = -1L)
        }
    }

    fun pushDirectPacket(packet: ByteArray) {
        if (!running.get() || activeModeIroh || packet.size < RdProtocol.HEADER_BYTES) return
        if (!directQueue.offer(packet)) {
            directQueue.poll()
            directQueue.offer(packet)
        }
    }

    fun stop() {
        synchronized(lifecycleLock) {
            running.set(false)
            sessionGen.incrementAndGet()
            activeHandle = -1L
            directQueue.clear()
            workerThread?.interrupt()
        }
    }

    fun release() = stop()

    private fun startWorkerLocked(irohMode: Boolean, handle: Long) {
        val prev = workerThread
        running.set(false)
        prev?.interrupt()
        directQueue.clear()
        val myGen = sessionGen.incrementAndGet()
        activeModeIroh = irohMode
        activeHandle = handle
        running.set(true)
        workerThread = Thread({
            Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO)
            try { prev?.join(300L) } catch (_: InterruptedException) {}
            if (!running.get() || sessionGen.get() != myGen) return@Thread
            runPlaybackLoop(myGen, irohMode, handle)
        }, "CmdLinkRdAudio").apply { isDaemon = true; start() }
    }

    private fun runPlaybackLoop(myGen: Long, irohMode: Boolean, handle: Long) {
        var track: AudioTrack? = createAudioTrack() ?: return
        try {
            while (running.get() && sessionGen.get() == myGen && !Thread.currentThread().isInterrupted) {
                val pkt: ByteArray? = if (irohMode) {
                    val t0 = SystemClock.elapsedRealtime()
                    val polled = IrohBridge.rdPollAudio(handle, POLL_TIMEOUT_MS)
                    if (polled == null) {
                        if (SystemClock.elapsedRealtime() - t0 < 10L) {
                            try { Thread.sleep(15L) } catch (_: InterruptedException) { break }
                        }
                        continue
                    }
                    polled
                } else {
                    try { directQueue.poll(POLL_TIMEOUT_MS.toLong(), TimeUnit.MILLISECONDS) } catch (_: InterruptedException) { break } ?: continue
                }
                if (!running.get() || sessionGen.get() != myGen || pkt == null) break
                val shortCount = decodeAdpcmFrame(pkt)
                if (shortCount <= 0) continue
                val active = track ?: createAudioTrack().also { track = it } ?: continue
                val written = active.write(pcmBuf, 0, shortCount, AudioTrack.WRITE_BLOCKING)
                if (written == AudioTrack.ERROR_DEAD_OBJECT || written < 0) {
                    releaseTrackQuietly(active); track = null
                }
            }
        } finally {
            releaseTrackQuietly(track)
        }
    }

    private fun decodeAdpcmFrame(packet: ByteArray): Int {
        if (packet.size < RdProtocol.HEADER_BYTES + 8) return 0
        if ((packet[0].toInt() and 0xFF) != RdProtocol.MSG_AUDIO_FRAME) return 0
        if ((packet[1].toInt() and 0xFF) != RdProtocol.AUDIO_FLAG_IMA_ADPCM) return 0
        val rateKhz = ((packet[2].toInt() and 0xFF) shl 8) or (packet[3].toInt() and 0xFF)
        val channels = ((packet[4].toInt() and 0xFF) shl 8) or (packet[5].toInt() and 0xFF)
        val samples = ((packet[6].toInt() and 0xFF) shl 8) or (packet[7].toInt() and 0xFF)
        if (rateKhz != 48 || channels != 2 || samples !in 1..MAX_SAMPLES_PER_FRAME) return 0
        val payloadLen = ((packet[12].toInt() and 0xFF) shl 24) or ((packet[13].toInt() and 0xFF) shl 16) or
            ((packet[14].toInt() and 0xFF) shl 8) or (packet[15].toInt() and 0xFF)
        if (payloadLen < 8 + samples || packet.size - RdProtocol.HEADER_BYTES < payloadLen) return 0

        val needed = samples * 2
        if (needed > pcmBuf.size) pcmBuf = ShortArray(needed)
        val out = pcmBuf
        val base = RdProtocol.HEADER_BYTES
        var predL = (packet[base].toInt() and 0xFF) or (packet[base + 1].toInt() shl 8)
        var idxL = (packet[base + 2].toInt() and 0xFF).coerceIn(0, 88)
        var predR = (packet[base + 4].toInt() and 0xFF) or (packet[base + 5].toInt() shl 8)
        var idxR = (packet[base + 6].toInt() and 0xFF).coerceIn(0, 88)

        var src = base + 8
        var dst = 0
        for (i in 0 until samples) {
            val packed = packet[src++].toInt() and 0xFF
            val cL = packed and 0x0F
            val cR = (packed ushr 4) and 0x0F

            val stepL = STEP_TABLE[idxL]
            var dL = stepL ushr 3
            if ((cL and 4) != 0) dL += stepL
            if ((cL and 2) != 0) dL += stepL ushr 1
            if ((cL and 1) != 0) dL += stepL ushr 2
            predL = (if ((cL and 8) != 0) predL - dL else predL + dL).coerceIn(-32768, 32767)
            idxL = (idxL + INDEX_TABLE[cL]).coerceIn(0, 88)

            val stepR = STEP_TABLE[idxR]
            var dR = stepR ushr 3
            if ((cR and 4) != 0) dR += stepR
            if ((cR and 2) != 0) dR += stepR ushr 1
            if ((cR and 1) != 0) dR += stepR ushr 2
            predR = (if ((cR and 8) != 0) predR - dR else predR + dR).coerceIn(-32768, 32767)
            idxR = (idxR + INDEX_TABLE[cR]).coerceIn(0, 88)

            out[dst++] = predL.toShort()
            out[dst++] = predR.toShort()
        }
        return dst
    }

    private fun createAudioTrack(): AudioTrack? {
        val minBytes = AudioTrack.getMinBufferSize(SAMPLE_RATE_HZ, AudioFormat.CHANNEL_OUT_STEREO, AudioFormat.ENCODING_PCM_16BIT)
        val bufBytes = maxOf(if (minBytes > 0) minBytes else MIN_BUFFER_BYTES, MIN_BUFFER_BYTES)
        val attrs = AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_UNKNOWN).build()
        val fmt = AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_16BIT).setChannelMask(AudioFormat.CHANNEL_OUT_STEREO).setSampleRate(SAMPLE_RATE_HZ).build()
        val modes = intArrayOf(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY, AudioTrack.PERFORMANCE_MODE_NONE)
        for (mode in modes) {
            try {
                val track = AudioTrack.Builder()
                    .setAudioAttributes(attrs)
                    .setAudioFormat(fmt)
                    .setBufferSizeInBytes(bufBytes)
                    .setTransferMode(AudioTrack.MODE_STREAM)
                    .setPerformanceMode(mode)
                    .build()
                if (track.state == AudioTrack.STATE_INITIALIZED) { track.play(); return track }
                track.release()
            } catch (_: Throwable) {}
        }
        return null
    }

    private fun releaseTrackQuietly(track: AudioTrack?) {
        if (track == null) return
        try { if (track.playState == AudioTrack.PLAYSTATE_PLAYING) track.pause(); track.flush() } catch (_: Throwable) {}
        try { track.release() } catch (_: Throwable) {}
    }

    companion object {
        private const val SAMPLE_RATE_HZ = 48_000
        private const val DEFAULT_PCM_SHORTS = 960
        private const val MAX_SAMPLES_PER_FRAME = 4800
        private const val MIN_BUFFER_BYTES = 7680
        private const val DIRECT_QUEUE_CAP = 12
        private const val POLL_TIMEOUT_MS = 40

        private val INDEX_TABLE = intArrayOf(-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8)
        private val STEP_TABLE = intArrayOf(
            7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80,
            88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598,
            658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327,
            3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289,
            16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767
        )
    }
}
