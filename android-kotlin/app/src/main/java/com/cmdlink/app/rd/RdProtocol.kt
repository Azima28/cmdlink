package com.cmdlink.app.rd

import android.graphics.Bitmap
import androidx.compose.ui.graphics.asImageBitmap
import org.json.JSONObject
import java.nio.ByteBuffer
import java.nio.ByteOrder

object RdProtocol {
    const val HEADER_BYTES: Int = 16

    const val MSG_VIDEO_FRAME: Int = 0x01
    const val MSG_CURSOR_MOVE: Int = 0x02
    const val MSG_CURSOR_SHAPE: Int = 0x03
    const val MSG_AUDIO_FRAME: Int = 0x04
    const val MSG_CTRL_JSON: Int = 0x10
    const val MSG_INPUT_MOUSE_MOVE: Int = 0x20
    const val MSG_INPUT_MOUSE_BTN: Int = 0x21
    const val MSG_INPUT_MOUSE_WHEEL: Int = 0x22
    const val MSG_INPUT_KEY: Int = 0x23
    const val MSG_INPUT_TEXT: Int = 0x24

    const val AUDIO_FLAG_OPUS: Int = 0x00
    const val AUDIO_FLAG_IMA_ADPCM: Int = 0x01
    const val MAX_CLIPBOARD_BYTES: Int = 128 * 1024

    const val FLAG_IDR: Int = 0x01
    const val FLAG_SHARP: Int = 0x02
    const val FLAG_HEVC: Int = 0x04

    const val BTN_LEFT: Int = 0
    const val BTN_RIGHT: Int = 1
    const val BTN_MIDDLE: Int = 2

    const val ACT_DOWN: Int = 0
    const val ACT_UP: Int = 1
    const val ACT_CLICK: Int = 2
    const val ACT_DBLCLICK: Int = 3

    const val KEY_DOWN: Int = 0
    const val KEY_UP: Int = 1
    const val KEY_PRESS: Int = 2

    data class FrameHeader(
        val msgType: Int,
        val flags: Int,
        val fieldA: Int,
        val fieldB: Int,
        val fieldC: Int,
        val seqOrId: Int,
        val payloadLen: Int
    )

    data class CursorMoveEvent(
        val x: Int,
        val y: Int,
        val visible: Boolean,
        val hotX: Int,
        val hotY: Int,
        val shapeId: Int,
        val mask30Only: Boolean
    )

    data class CtrlJsonResult(
        val state: RdUiState,
        val clipboardText: String? = null,
        val consentPendingNow: Boolean = false,
        val consentDeniedNow: Boolean = false,
        val disableAutoSizePref: Boolean = false,
        val virtualDisplayBanner: String? = null
    )

    fun decodeHeader(bytes: ByteArray): FrameHeader? {
        if (bytes.size < HEADER_BYTES) return null
        val payloadLen = readI32BE(bytes, 12)
        if (payloadLen < 0 || bytes.size - HEADER_BYTES < payloadLen) return null
        return FrameHeader(
            msgType = bytes[0].toInt() and 0xFF,
            flags = bytes[1].toInt() and 0xFF,
            fieldA = readU16BE(bytes, 2),
            fieldB = readU16BE(bytes, 4),
            fieldC = readU16BE(bytes, 6),
            seqOrId = readI32BE(bytes, 8),
            payloadLen = payloadLen
        )
    }

    fun decodeCursorMove(hdr: FrameHeader): CursorMoveEvent = CursorMoveEvent(
        x = hdr.fieldA.coerceIn(0, 65535), y = hdr.fieldB.coerceIn(0, 65535),
        visible = (hdr.flags and 0x01) != 0, hotX = (hdr.fieldC ushr 8) and 0xFF,
        hotY = hdr.fieldC and 0xFF, shapeId = hdr.seqOrId, mask30Only = false
    )

    fun unpackJniCursorMove(packed: Long): CursorMoveEvent? {
        if (packed < 0L) return null
        return CursorMoveEvent(
            x = (packed and 0xFFFFL).toInt().coerceIn(0, 65535),
            y = ((packed ushr 16) and 0xFFFFL).toInt().coerceIn(0, 65535),
            visible = ((packed ushr 32) and 1L) != 0L,
            hotX = 0, hotY = 0,
            shapeId = ((packed ushr 33) and 0x3FFF_FFFFL).toInt(),
            mask30Only = true
        )
    }

    fun decodeCursorShape(bytes: ByteArray, hdr: FrameHeader? = decodeHeader(bytes)): CursorShapeData? {
        val h = hdr ?: return null
        if (h.msgType != MSG_CURSOR_SHAPE) return null
        val w = h.fieldA; val hh = h.fieldB
        if (w <= 0 || hh <= 0 || w > 128 || hh > 128) return null
        val expectedBytes = w * hh * 4
        if (h.payloadLen < expectedBytes || bytes.size - HEADER_BYTES < expectedBytes) return null
        val hotX = ((h.fieldC ushr 8) and 0xFF).coerceIn(0, w - 1)
        val hotY = (h.fieldC and 0xFF).coerceIn(0, hh - 1)
        val pixels = IntArray(w * hh); var src = HEADER_BYTES
        for (i in pixels.indices) {
            val r = bytes[src].toInt() and 0xFF; val g = bytes[src + 1].toInt() and 0xFF
            val b = bytes[src + 2].toInt() and 0xFF; val a = bytes[src + 3].toInt() and 0xFF
            pixels[i] = (a shl 24) or (r shl 16) or (g shl 8) or b; src += 4
        }
        val bmp = Bitmap.createBitmap(w, hh, Bitmap.Config.ARGB_8888)
        bmp.setPixels(pixels, 0, w, 0, 0, w, hh)
        return CursorShapeData(h.seqOrId, w, hh, hotX, hotY, bmp.asImageBitmap())
    }

    fun encodeCtrlJsonFrame(json: String): ByteArray =
        encodePacket(MSG_CTRL_JSON, 0, 0, 0, 0, 0, json.toByteArray(Charsets.UTF_8))

    fun encodeMouseMove(monitorIdx: Int, normX: Int, normY: Int): ByteArray =
        encodePacket(MSG_INPUT_MOUSE_MOVE, monitorIdx and 0xFF, normX.coerceIn(0, 65535), normY.coerceIn(0, 65535), 0, 0, null)

    fun encodeMouseButton(monitorIdx: Int, normX: Int, normY: Int, button: Int, action: Int): ByteArray =
        encodePacket(MSG_INPUT_MOUSE_BTN, monitorIdx and 0xFF, normX.coerceIn(0, 65535), normY.coerceIn(0, 65535), ((button and 0xFF) shl 8) or (action and 0xFF), 0, null)

    fun encodeMouseWheel(monitorIdx: Int, normX: Int, normY: Int, dx: Int, dy: Int): ByteArray =
        encodePacket(MSG_INPUT_MOUSE_WHEEL, monitorIdx and 0xFF, normX.coerceIn(0, 65535), normY.coerceIn(0, 65535), dy.coerceIn(-32768, 32767).toShort().toInt() and 0xFFFF, dx.coerceIn(-32768, 32767).toShort().toInt(), null)

    fun encodeKey(action: Int, ctrl: Boolean, alt: Boolean, shift: Boolean, win: Boolean, keyName: String): ByteArray {
        var mods = 0
        if (ctrl) mods = mods or 0x01; if (alt) mods = mods or 0x02
        if (shift) mods = mods or 0x04; if (win) mods = mods or 0x08
        return encodePacket(MSG_INPUT_KEY, action and 0xFF, mods, 0, 0, 0, normalizeKeyName(keyName).toByteArray(Charsets.UTF_8))
    }

    fun encodeText(text: String): ByteArray =
        encodePacket(MSG_INPUT_TEXT, 0, 0, 0, 0, 0, text.toByteArray(Charsets.UTF_8))

    fun normalizeKeyName(raw: String): String {
        if (raw == " ") return "space"
        return when (val low = raw.trim().lowercase()) {
            "esc" -> "escape"
            "del" -> "delete"
            "bksp" -> "backspace"
            "ins" -> "insert"
            "return" -> "enter"
            "pageup" -> "pgup"
            "pagedown" -> "pgdn"
            else -> low
        }
    }

    fun buildStartJson(
        monitor: Int,
        preset: RdPreset,
        autoSize: Boolean = false,
        viewW: Int = 0,
        viewH: Int = 0,
        phoneDpi: Int = 0
    ): String = JSONObject().apply {
        val (maxW, maxH) = preset.resolveLimits(viewH > viewW && viewW > 0)
        put("t", "start")
        put("monitor", monitor.coerceAtLeast(0))
        put("max_w", maxW)
        put("max_h", maxH)
        put("max_fps", preset.maxFps)
        put("preset", preset.id)
        put("auto_size", autoSize)
        put("view_w", viewW.coerceAtLeast(0))
        put("view_h", viewH.coerceAtLeast(0))
        put("phone_dpi", phoneDpi.coerceAtLeast(0))
    }.toString()

    fun buildDisplayConfigJson(autoSize: Boolean, viewW: Int, viewH: Int, phoneDpi: Int): String = JSONObject().apply {
        put("t", "display_config")
        put("auto_size", autoSize)
        put("view_w", viewW.coerceAtLeast(0))
        put("view_h", viewH.coerceAtLeast(0))
        put("phone_dpi", phoneDpi.coerceAtLeast(0))
    }.toString()

    fun buildPauseJson(): String = """{"t":"pause"}"""
    fun buildResumeJson(): String = """{"t":"resume"}"""
    fun buildPliJson(): String = """{"t":"pli"}"""
    fun buildSasJson(): String = """{"t":"sas"}"""

    fun buildAudioJson(enabled: Boolean): String = JSONObject().apply {
        put("t", "audio")
        put("enabled", enabled)
    }.toString()

    fun buildClipboardSetJson(text: String): String = JSONObject().apply {
        put("t", "clipboard_set")
        put("text", clampUtf8(text))
    }.toString()

    fun buildPrivacyScreenJson(enabled: Boolean): String = JSONObject().apply {
        put("t", "privacy_screen")
        put("enabled", enabled)
    }.toString()

    fun clampUtf8(text: String, maxBytes: Int = MAX_CLIPBOARD_BYTES): String {
        if (maxBytes <= 0 || text.isEmpty()) return ""
        val bytes = text.toByteArray(Charsets.UTF_8)
        if (bytes.size <= maxBytes) return text
        var end = maxBytes
        while (end > 0 && (bytes[end].toInt() and 0xC0) == 0x80) {
            end--
        }
        return String(bytes, 0, end, Charsets.UTF_8)
    }

    fun buildPresetJson(preset: RdPreset, monitor: Int, isPortraitView: Boolean = false): String = JSONObject().apply {
        val (maxW, maxH) = preset.resolveLimits(isPortraitView)
        put("t", "preset")
        put("mode", preset.id)
        put("monitor", monitor.coerceAtLeast(0))
        put("max_w", maxW)
        put("max_h", maxH)
        put("max_fps", preset.maxFps)
    }.toString()

    fun buildTelemetryJson(
        decodeMs: Int,
        dropped: Int,
        queueDepth: Int,
        thermal: Int,
        viewW: Int,
        viewH: Int,
        zoom: Float
    ): String = JSONObject().apply {
        put("t", "telemetry")
        put("decode_ms", decodeMs.coerceAtLeast(0))
        put("dropped", dropped.coerceAtLeast(0))
        put("queue_depth", queueDepth.coerceAtLeast(0))
        put("thermal", thermal.coerceAtLeast(0))
        put("view_w", viewW.coerceAtLeast(0))
        put("view_h", viewH.coerceAtLeast(0))
        put("zoom", String.format(java.util.Locale.US, "%.2f", zoom.coerceIn(1.0f, 8.0f)).toDouble())
    }.toString()

    fun parseServerCtrlJson(raw: String, cur: RdUiState, decodeMs: Int, droppedFrames: Int): RdUiState =
        parseServerCtrlEvent(raw, cur, decodeMs, droppedFrames).state

    private fun parseMonitorList(arr: org.json.JSONArray?): List<RdMonitor> {
        val list = ArrayList<RdMonitor>(arr?.length() ?: 0)
        if (arr != null) {
            for (i in 0 until arr.length()) {
                val m = arr.getJSONObject(i)
                list.add(RdMonitor(
                    id = m.optInt("id", i), name = m.optString("name", "Display ${i + 1}"),
                    width = m.optInt("w", 1920), height = m.optInt("h", 1080),
                    primary = m.optBoolean("primary", i == 0), isVirtual = m.optBoolean("is_virtual", false),
                    dpiPct = m.optInt("dpi_pct", 100)
                ))
            }
        }
        return list
    }

    fun parseServerCtrlEvent(raw: String, cur: RdUiState, decodeMs: Int, droppedFrames: Int): CtrlJsonResult {
        return try {
            val j = JSONObject(raw)
            when (j.optString("t")) {
                "hello" -> {
                    val list = parseMonitorList(j.optJSONArray("monitors"))
                    val vdSupported = j.optBoolean("virtual_display_supported", cur.virtualDisplaySupported)
                    val activeMon = if (list.any { it.id == cur.activeMonitor }) cur.activeMonitor
                    else list.firstOrNull { it.primary }?.id ?: list.firstOrNull()?.id ?: 0
                    val activeVirt = list.firstOrNull { it.id == activeMon }?.takeIf { it.isVirtual }
                    val vdActive = if (j.has("virtual_display_active")) j.optBoolean("virtual_display_active", false) else (activeVirt != null)
                    CtrlJsonResult(cur.copy(
                        monitors = list, activeMonitor = activeMon,
                        encoderName = j.optString("encoder", "").ifBlank { cur.encoderName },
                        hostName = j.optString("host_name", "").ifBlank { cur.hostName },
                        virtualDisplaySupported = vdSupported, virtualDisplayActive = vdActive,
                        virtualDisplayWidth = j.optInt("virtual_display_w", activeVirt?.width ?: cur.virtualDisplayWidth),
                        virtualDisplayHeight = j.optInt("virtual_display_h", activeVirt?.height ?: cur.virtualDisplayHeight),
                        virtualDisplayHint = j.optString("virtual_display_hint", cur.virtualDisplayHint)
                    ))
                }
                "monitors_updated" -> {
                    val list = parseMonitorList(j.optJSONArray("monitors"))
                    val reqMon = when { j.has("active_monitor") -> j.optInt("active_monitor", cur.activeMonitor); j.has("monitor") -> j.optInt("monitor", cur.activeMonitor); else -> cur.activeMonitor }
                    val activeMon = if (list.any { it.id == reqMon }) reqMon else list.firstOrNull { it.primary }?.id ?: list.firstOrNull()?.id ?: 0
                    val vdSupported = if (j.has("virtual_display_supported")) j.optBoolean("virtual_display_supported", cur.virtualDisplaySupported) else cur.virtualDisplaySupported
                    val activeVirt = list.firstOrNull { it.id == activeMon }?.takeIf { it.isVirtual }
                    val anyVirt = list.any { it.isVirtual }
                    val vdActive = when {
                        j.has("virtual_display_active") -> j.optBoolean("virtual_display_active", false)
                        activeVirt != null -> true
                        anyVirt -> cur.virtualDisplayActive
                        else -> false
                    }
                    CtrlJsonResult(cur.copy(
                        monitors = list, activeMonitor = activeMon, virtualDisplaySupported = vdSupported, virtualDisplayActive = vdActive,
                        virtualDisplayWidth = if (vdActive) (activeVirt?.width ?: cur.virtualDisplayWidth) else 0,
                        virtualDisplayHeight = if (vdActive) (activeVirt?.height ?: cur.virtualDisplayHeight) else 0
                    ))
                }
                "virtual_display_state" -> {
                    val supported = if (j.has("supported")) j.optBoolean("supported", cur.virtualDisplaySupported) else cur.virtualDisplaySupported
                    val active = supported && j.optBoolean("active", false)
                    val vw = if (active) j.optInt("width", j.optInt("w", cur.virtualDisplayWidth)) else 0
                    val vh = if (active) j.optInt("height", j.optInt("h", cur.virtualDisplayHeight)) else 0
                    val msg = if (j.isNull("message")) "" else j.optString("message", "").trim()
                    val errVal = if (j.isNull("error")) "" else j.optString("error", "").trim()
                    val hintVal = if (j.isNull("hint")) "" else j.optString("hint", "").trim()
                    val detailVal = if (j.isNull("detail")) "" else j.optString("detail", "").trim()
                    val reasonVal = if (j.isNull("reason")) "" else j.optString("reason", "").trim()
                    val hint = msg.ifBlank { errVal }.ifBlank { hintVal }.ifBlank { detailVal }.ifBlank { reasonVal }
                    val nextMon = when {
                        j.has("active_monitor") && !j.isNull("active_monitor") -> j.optInt("active_monitor", cur.activeMonitor)
                        j.has("monitor_id") && !j.isNull("monitor_id") -> j.optInt("monitor_id", cur.activeMonitor)
                        j.has("monitor") && !j.isNull("monitor") -> j.optInt("monitor", cur.activeMonitor)
                        else -> cur.activeMonitor
                    }
                    val disableAutoSize = !supported && cur.autoSizeVirtualDisplay
                    val nextAutoSize = if (!supported) false else cur.autoSizeVirtualDisplay
                    val errBanner = when {
                        disableAutoSize -> "Install Phone Virtual Display in CmdLink PC -> Security"
                        !active && errVal.isNotBlank() -> errVal
                        !active && supported && msg.isNotBlank() -> msg
                        !active && supported && cur.autoSizeVirtualDisplay && hint.isNotBlank() -> hint
                        else -> null
                    }
                    CtrlJsonResult(
                        state = cur.copy(
                            autoSizeVirtualDisplay = nextAutoSize,
                            virtualDisplaySupported = supported,
                            virtualDisplayActive = active,
                            virtualDisplayWidth = vw,
                            virtualDisplayHeight = vh,
                            virtualDisplayHint = hint,
                            activeMonitor = nextMon
                        ),
                        disableAutoSizePref = disableAutoSize,
                        virtualDisplayBanner = errBanner
                    )
                }
                "stats" -> {
                    val fpsVal = j.optInt("fps", cur.fps)
                    CtrlJsonResult(
                        cur.copy(
                            fps = fpsVal,
                            kbps = j.optInt("kbps", cur.kbps),
                            videoWidth = j.optInt("w", cur.videoWidth).takeIf { it > 0 } ?: cur.videoWidth,
                            videoHeight = j.optInt("h", cur.videoHeight).takeIf { it > 0 } ?: cur.videoHeight,
                            encMs = j.optInt("enc_ms", cur.encMs),
                            decodeMs = decodeMs,
                            droppedFrames = droppedFrames,
                            activePath = j.optString("path", cur.activePath).ifBlank { cur.activePath },
                            encoderName = j.optString("encoder", cur.encoderName).ifBlank { cur.encoderName },
                            adaptReason = j.optString("adapt", cur.adaptReason).ifBlank { "optimal" },
                            consentPending = if (cur.consentPending && fpsVal > 0) false else cur.consentPending
                        )
                    )
                }
                "host_state" -> {
                    val st = j.optString("state", "ok").ifBlank { "ok" }
                    val clearConsent = cur.consentPending && (st == "uac_or_locked" || st == "no_display" || st == "encoder_error" || st == "paused_by_host")
                    CtrlJsonResult(
                        cur.copy(
                            hostState = st,
                            hostStateDetail = j.optString("detail", ""),
                            consentPending = if (clearConsent) false else cur.consentPending
                        )
                    )
                }
                "clipboard_update" -> {
                    val text = if (j.isNull("text")) "" else j.optString("text", "")
                    CtrlJsonResult(cur, clipboardText = text.takeIf { it.isNotEmpty() })
                }
                "privacy_state" -> {
                    val supported = j.optBoolean("supported", true)
                    val enabled = supported && j.optBoolean("enabled", false)
                    CtrlJsonResult(cur.copy(privacyScreenSupported = supported, privacyScreenEnabled = enabled))
                }
                "consent_pending" -> {
                    val timeoutS = j.optInt("timeout_s", 30).coerceIn(1, 300)
                    CtrlJsonResult(
                        state = cur.copy(consentPending = true, consentTimeoutSec = timeoutS, consentDeniedReason = null),
                        consentPendingNow = true
                    )
                }
                "consent_denied" -> {
                    val reason = j.optString("reason", "").trim().ifBlank { "Connection request was denied on the PC." }
                    CtrlJsonResult(
                        state = cur.copy(consentPending = false, consentDeniedReason = reason),
                        consentDeniedNow = true
                    )
                }
                else -> CtrlJsonResult(cur)
            }
        } catch (_: Exception) {
            CtrlJsonResult(cur)
        }
    }

    private fun encodePacket(
        msgType: Int,
        flags: Int,
        fieldA: Int,
        fieldB: Int,
        fieldC: Int,
        seqOrId: Int,
        payload: ByteArray?
    ): ByteArray {
        val len = payload?.size ?: 0
        val buf = ByteBuffer.allocate(HEADER_BYTES + len).order(ByteOrder.BIG_ENDIAN)
        buf.put((msgType and 0xFF).toByte())
        buf.put((flags and 0xFF).toByte())
        buf.putShort((fieldA and 0xFFFF).toShort())
        buf.putShort((fieldB and 0xFFFF).toShort())
        buf.putShort((fieldC and 0xFFFF).toShort())
        buf.putInt(seqOrId)
        buf.putInt(len)
        if (payload != null && len > 0) buf.put(payload)
        return buf.array()
    }

    private fun readU16BE(b: ByteArray, off: Int): Int =
        ((b[off].toInt() and 0xFF) shl 8) or (b[off + 1].toInt() and 0xFF)

    private fun readI32BE(b: ByteArray, off: Int): Int =
        ((b[off].toInt() and 0xFF) shl 24) or
            ((b[off + 1].toInt() and 0xFF) shl 16) or
            ((b[off + 2].toInt() and 0xFF) shl 8) or
            (b[off + 3].toInt() and 0xFF)
}
