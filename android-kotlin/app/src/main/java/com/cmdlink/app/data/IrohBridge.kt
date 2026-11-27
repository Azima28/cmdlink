package com.cmdlink.app.data

import android.content.Context
import org.json.JSONObject
import java.io.File
import java.nio.ByteBuffer
import java.util.concurrent.atomic.AtomicBoolean

/**
 * JNI bridge to the Rust cmdlink_p2p (Iroh QUIC P2P) native library.
 * Loads safely so devices or builds without native libs degrade to LAN/Tailscale.
 */
object IrohBridge {
    val isAvailable: Boolean
    private val initialized = AtomicBoolean(false)
    @Volatile
    var localNodeId: String = ""
        private set

    init {
        isAvailable = try {
            System.loadLibrary("cmdlink_p2p")
            true
        } catch (_: UnsatisfiedLinkError) {
            false
        } catch (_: Throwable) {
            false
        }
    }

    @JvmStatic
    external fun nativeInitContext(appContext: Context)

    @JvmStatic
    private external fun nativeInitIdentity(keyPath: String): String

    @JvmStatic
    private external fun nativeGetPathInfo(nodeId: String): String

    @JvmStatic
    external fun nativeStartTunnel(nodeId: String, relayUrl: String, pin: String): Int

    @JvmStatic
    external fun nativeProbePeer(nodeId: String, relayUrl: String): Long

    @JvmStatic
    external fun nativeStopTunnel(localPort: Int)

    @JvmStatic
    external fun nativeNotifyNetworkChange()

    @JvmStatic
    external fun nativeLastError(): String

    // --- Phase 2: RD2 Low-Latency Remote Desktop JNI Bindings (cmdlink/2) ---

    const val RD_RING_BYTES: Int = 8 * 1024 * 1024
    const val RD_RING_MAGIC: Int = 0x434D4452
    const val RD_RING_SLOT_COUNT: Int = 32
    const val RD_RING_DATA_OFFSET: Int = 1088

    @JvmStatic
    external fun nativeRdConnect(nodeId: String, relayUrl: String, pin: String, label: String): Long

    @JvmStatic
    external fun nativeRdAttachRing(handle: Long, ringBuf: ByteBuffer): Boolean

    @JvmStatic
    external fun nativeRdWaitFrame(handle: Long, timeoutMs: Int): Int

    @JvmStatic
    external fun nativeRdSendCtrl(handle: Long, json: String): Boolean

    @JvmStatic
    external fun nativeRdSendInput(handle: Long, packet: ByteArray): Boolean

    @JvmStatic
    external fun nativeRdPollCtrl(handle: Long): String

    @JvmStatic
    external fun nativeRdPollCursorMove(handle: Long): Long

    @JvmStatic
    external fun nativeRdPollCursorShape(handle: Long): ByteArray?

    @JvmStatic
    external fun nativeRdPollAudio(handle: Long, timeoutMs: Int): ByteArray?

    @JvmStatic
    external fun nativeRdClose(handle: Long)

    fun isValidRdHandle(handle: Long): Boolean = handle != 0L && handle != -1L

    fun rdConnect(nodeId: String, relayUrl: String = "", pin: String, label: String = "Android"): Long {
        if (!isAvailable || nodeId.isBlank() || pin.isBlank()) return -1L
        val cleanLabel = label.trim().ifBlank { "Android" }
        return try {
            nativeRdConnect(nodeId.trim(), relayUrl.trim(), pin.trim(), cleanLabel)
        } catch (_: UnsatisfiedLinkError) {
            -1L
        } catch (_: Throwable) {
            -1L
        }
    }

    fun rdAttachRing(handle: Long, ringBuf: ByteBuffer): Boolean {
        if (!isAvailable || !isValidRdHandle(handle) || !ringBuf.isDirect) return false
        return try {
            nativeRdAttachRing(handle, ringBuf)
        } catch (_: UnsatisfiedLinkError) {
            false
        } catch (_: Throwable) {
            false
        }
    }

    fun rdWaitFrame(handle: Long, timeoutMs: Int): Int {
        if (!isAvailable || !isValidRdHandle(handle)) return -1
        return try {
            nativeRdWaitFrame(handle, timeoutMs.coerceAtLeast(1))
        } catch (_: UnsatisfiedLinkError) {
            -1
        } catch (_: Throwable) {
            -1
        }
    }

    fun rdSendCtrl(handle: Long, json: String): Boolean {
        if (!isAvailable || !isValidRdHandle(handle) || json.isBlank()) return false
        return try {
            nativeRdSendCtrl(handle, json)
        } catch (_: UnsatisfiedLinkError) {
            false
        } catch (_: Throwable) {
            false
        }
    }

    fun rdSendInput(handle: Long, packet: ByteArray): Boolean {
        if (!isAvailable || !isValidRdHandle(handle) || packet.isEmpty()) return false
        return try {
            nativeRdSendInput(handle, packet)
        } catch (_: UnsatisfiedLinkError) {
            false
        } catch (_: Throwable) {
            false
        }
    }

    fun rdPollCtrl(handle: Long): String {
        if (!isAvailable || !isValidRdHandle(handle)) return ""
        return try {
            nativeRdPollCtrl(handle)
        } catch (_: UnsatisfiedLinkError) {
            ""
        } catch (_: Throwable) {
            ""
        }
    }

    fun rdPollCursorMove(handle: Long): Long {
        if (!isAvailable || !isValidRdHandle(handle)) return -1L
        return try {
            nativeRdPollCursorMove(handle)
        } catch (_: UnsatisfiedLinkError) {
            -1L
        } catch (_: Throwable) {
            -1L
        }
    }

    fun rdPollCursorShape(handle: Long): ByteArray? {
        if (!isAvailable || !isValidRdHandle(handle)) return null
        return try {
            nativeRdPollCursorShape(handle)
        } catch (_: UnsatisfiedLinkError) {
            null
        } catch (_: Throwable) {
            null
        }
    }

    fun rdPollAudio(handle: Long, timeoutMs: Int): ByteArray? {
        if (!isAvailable || !isValidRdHandle(handle)) return null
        return try {
            nativeRdPollAudio(handle, timeoutMs.coerceAtLeast(0))
        } catch (_: UnsatisfiedLinkError) {
            null
        } catch (_: Throwable) {
            null
        }
    }

    fun rdClose(handle: Long) {
        if (!isAvailable || !isValidRdHandle(handle)) return
        try {
            nativeRdClose(handle)
        } catch (_: UnsatisfiedLinkError) {
        } catch (_: Throwable) {
        }
    }

    fun init(appContext: Context) {
        if (!isAvailable) return
        if (initialized.compareAndSet(false, true)) {
            val ctx = appContext.applicationContext ?: appContext
            try {
                nativeInitContext(ctx)
            } catch (_: UnsatisfiedLinkError) {
                initialized.set(false)
            }
        }
    }

    fun initIdentity(context: Context): String {
        if (!isAvailable) return ""
        val ctx = context.applicationContext ?: context
        val keyPath = File(ctx.filesDir, "iroh_client.key").absolutePath
        return try {
            val id = nativeInitIdentity(keyPath).trim()
            if (id.isNotEmpty() && !id.startsWith("error", ignoreCase = true)) {
                localNodeId = id
            }
            id
        } catch (_: UnsatisfiedLinkError) {
            ""
        } catch (_: Throwable) {
            ""
        }
    }

    fun getPathInfo(nodeId: String): IrohPathInfo? {
        if (!isAvailable || nodeId.isBlank()) return null
        val raw = try {
            nativeGetPathInfo(nodeId.trim()).trim()
        } catch (_: UnsatisfiedLinkError) {
            return null
        } catch (_: Throwable) {
            return null
        }
        if (raw.isEmpty()) return null
        return parsePathInfo(raw)
    }

    private fun parsePathInfo(raw: String): IrohPathInfo? {
        if (!raw.startsWith("{")) {
            val low = raw.lowercase()
            return when {
                low.contains("lan") -> IrohPathInfo(kind = "lan")
                low.contains("direct") -> IrohPathInfo(kind = "direct")
                low.contains("relay") -> IrohPathInfo(kind = "relay")
                else -> null
            }
        }
        return try {
            val j = JSONObject(raw)
            if (j.has("connected") && !j.optBoolean("connected", false)) {
                return null
            }
            if (j.optBoolean("ok", true).not() && j.optString("error").isNotBlank()) {
                return null
            }
            val rawKind = sequenceOf("kind", "path_type", "path", "type", "mode")
                .map { k -> if (j.isNull(k)) "" else j.optString(k, "") }
                .firstOrNull { it.isNotBlank() }
                .orEmpty()
                .lowercase()
            val normKind = when {
                rawKind.contains("lan") -> "lan"
                rawKind.contains("mixed") -> "mixed"
                rawKind.contains("direct") -> "direct"
                rawKind.contains("relay") -> "relay"
                j.has("is_direct") -> if (j.optBoolean("is_direct")) "direct" else "relay"
                j.has("direct") -> if (j.optBoolean("direct")) "direct" else "relay"
                else -> "unknown"
            }
            val rtt = when {
                j.has("rtt_ms") && !j.isNull("rtt_ms") -> j.optLong("rtt_ms", -1L)
                j.has("rttMs") && !j.isNull("rttMs") -> j.optLong("rttMs", -1L)
                j.has("latency_ms") && !j.isNull("latency_ms") -> j.optLong("latency_ms", -1L)
                else -> -1L
            }
            val addr = listOf("remote_addr", "addr", "ip")
                .firstNotNullOfOrNull { k -> j.optString(k, "").takeIf { !j.isNull(k) && it.isNotBlank() } }
                .orEmpty()
            val relay = listOf("relay_url", "relay")
                .firstNotNullOfOrNull { k -> j.optString(k, "").takeIf { !j.isNull(k) && it.isNotBlank() } }
                .orEmpty()
            val isRelayAddr = normKind == "relay" && relay.isEmpty() &&
                (addr.startsWith("http://", ignoreCase = true) || addr.startsWith("https://", ignoreCase = true))
            IrohPathInfo(
                kind = normKind,
                rttMs = rtt,
                remoteAddr = if (isRelayAddr) "" else addr,
                relayUrl = if (isRelayAddr) addr else relay
            )
        } catch (_: Exception) {
            null
        }
    }

    fun startTunnel(nodeId: String, relayUrl: String = "", pin: String): Int {
        if (!isAvailable || nodeId.isBlank() || pin.isBlank()) return -1
        return try {
            nativeStartTunnel(nodeId.trim(), relayUrl.trim(), pin)
        } catch (_: UnsatisfiedLinkError) {
            -1
        }
    }

    fun probePeer(nodeId: String, relayUrl: String = ""): Long {
        if (!isAvailable || nodeId.isBlank()) return -1L
        return try {
            nativeProbePeer(nodeId.trim(), relayUrl.trim())
        } catch (_: UnsatisfiedLinkError) {
            -1L
        }
    }

    fun stopTunnel(localPort: Int) {
        if (!isAvailable || localPort <= 0) return
        try {
            nativeStopTunnel(localPort)
        } catch (_: UnsatisfiedLinkError) {
        }
    }

    fun notifyNetworkChange() {
        if (!isAvailable) return
        try {
            nativeNotifyNetworkChange()
        } catch (_: UnsatisfiedLinkError) {
        }
    }

    fun lastError(): String {
        if (!isAvailable) return "Iroh P2P library not bundled in this build"
        return try {
            nativeLastError()
        } catch (_: UnsatisfiedLinkError) {
            "Iroh native symbol unavailable"
        }
    }
}
