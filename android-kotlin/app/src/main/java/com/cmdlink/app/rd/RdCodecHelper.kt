package com.cmdlink.app.rd

import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Build
import android.view.Surface

internal data class ConfiguredCodec(
    val codec: MediaCodec,
    val maxW: Int,
    val maxH: Int,
    val codecName: String = "",
    val isSoftware: Boolean = false
)

internal object RdCodecHelper {
    private data class FormatAttempt(
        val maxCaps: Boolean,
        val lowLatency: Boolean,
        val operatingRate: Boolean,
        val colorMetadata: Boolean
    )

    private val ATTEMPTS = listOf(
        FormatAttempt(maxCaps = true, lowLatency = true, operatingRate = true, colorMetadata = true),
        FormatAttempt(maxCaps = true, lowLatency = true, operatingRate = false, colorMetadata = true),
        FormatAttempt(maxCaps = false, lowLatency = true, operatingRate = true, colorMetadata = true),
        FormatAttempt(maxCaps = false, lowLatency = true, operatingRate = false, colorMetadata = true),
        FormatAttempt(maxCaps = true, lowLatency = false, operatingRate = true, colorMetadata = true),
        FormatAttempt(maxCaps = true, lowLatency = false, operatingRate = false, colorMetadata = true),
        FormatAttempt(maxCaps = false, lowLatency = false, operatingRate = false, colorMetadata = true),
        FormatAttempt(maxCaps = false, lowLatency = false, operatingRate = false, colorMetadata = false)
    )

    fun configure(
        mime: String,
        rawW: Int,
        rawH: Int,
        surface: Surface,
        preferSoftware: Boolean = false,
        excludedCodecNames: Set<String> = emptySet()
    ): ConfiguredCodec? {
        val w = rawW.coerceIn(16, 4096)
        val h = rawH.coerceIn(16, 4096)
        val triedNames = HashSet<String>(excludedCodecNames)

        if (!preferSoftware) {
            val (capW, capH) = queryMaxSupportedSize(mime, w, h)
            tryConfigureWithFactory(mime, w, h, capW, capH, surface, triedNames, knownSoftware = false) {
                MediaCodec.createDecoderByType(mime)
            }?.let { return it }

            for ((hwName, hwInfo) in findHardwareDecoders(mime)) {
                if (hwName in triedNames) continue
                val (hwCapW, hwCapH) = queryCodecMaxSupportedSize(hwInfo, mime, w, h) ?: (capW to capH)
                tryConfigureWithFactory(mime, w, h, hwCapW, hwCapH, surface, triedNames, knownSoftware = false) {
                    MediaCodec.createByCodecName(hwName)
                }?.let { return it }
            }
        }

        for ((swName, swInfo) in findSoftwareDecoders(mime)) {
            if (swName in triedNames) continue
            val (swCapW, swCapH) = if (swInfo != null) {
                queryCodecMaxSupportedSize(swInfo, mime, w, h) ?: (w to h)
            } else {
                w to h
            }
            tryConfigureWithFactory(mime, w, h, swCapW, swCapH, surface, triedNames, knownSoftware = true) {
                MediaCodec.createByCodecName(swName)
            }?.let { return it }
        }
        return null
    }

    private fun tryConfigureWithFactory(
        mime: String,
        w: Int,
        h: Int,
        capW: Int,
        capH: Int,
        surface: Surface,
        triedNames: MutableSet<String>,
        knownSoftware: Boolean,
        createCodec: () -> MediaCodec
    ): ConfiguredCodec? {
        var resolvedName = ""
        for (attempt in ATTEMPTS) {
            val fmt = buildFormat(mime, w, h, capW, capH, attempt)
            val candidate = try {
                createCodec()
            } catch (_: Throwable) {
                return null
            }
            val actualName = try { candidate.name } catch (_: Throwable) { "" }
            if (actualName.isNotEmpty()) {
                if (actualName in triedNames) {
                    try { candidate.release() } catch (_: Throwable) {}
                    return null
                }
                resolvedName = actualName
            }
            try {
                candidate.configure(fmt, surface, null, 0)
                candidate.setVideoScalingMode(MediaCodec.VIDEO_SCALING_MODE_SCALE_TO_FIT)
                candidate.start()
                val effMaxW = if (attempt.maxCaps) capW else w
                val effMaxH = if (attempt.maxCaps) capH else h
                val isSw = knownSoftware || isSoftwareCodecName(actualName)
                return ConfiguredCodec(candidate, effMaxW, effMaxH, actualName, isSw)
            } catch (_: Throwable) {
                try {
                    candidate.release()
                } catch (_: Throwable) {
                }
            }
        }
        if (resolvedName.isNotEmpty()) triedNames.add(resolvedName)
        return null
    }

    private fun findHardwareDecoders(mime: String): List<Pair<String, MediaCodecInfo>> {
        val result = ArrayList<Pair<String, MediaCodecInfo>>()
        try {
            val list = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos
            for (info in list) {
                if (!info.isEncoder && !isSoftwareDecoder(info) &&
                    info.supportedTypes.any { it.equals(mime, ignoreCase = true) }
                ) {
                    result.add(info.name to info)
                }
            }
        } catch (_: Throwable) {
        }
        return result
    }

    private fun findSoftwareDecoders(mime: String): List<Pair<String, MediaCodecInfo?>> {
        val result = LinkedHashMap<String, MediaCodecInfo?>()
        try {
            val list = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos
            for (info in list) {
                if (!info.isEncoder && isSoftwareDecoder(info) &&
                    info.supportedTypes.any { it.equals(mime, ignoreCase = true) }
                ) {
                    result[info.name] = info
                }
            }
        } catch (_: Throwable) {
        }
        val explicitNames = when {
            mime.equals(MediaFormat.MIMETYPE_VIDEO_AVC, ignoreCase = true) ->
                listOf("c2.android.avc.decoder", "OMX.google.h264.decoder")
            mime.equals(MediaFormat.MIMETYPE_VIDEO_HEVC, ignoreCase = true) ->
                listOf("c2.android.hevc.decoder", "OMX.google.hevc.decoder")
            else -> emptyList()
        }
        for (name in explicitNames) {
            if (!result.containsKey(name)) result[name] = null
        }
        return result.entries.map { it.key to it.value }
    }

    private fun queryMaxSupportedSize(mime: String, minW: Int, minH: Int): Pair<Int, Int> {
        val isPortrait = minH > minW
        val fallbackW = maxOf(if (isPortrait) 1080 else 1920, minW).coerceAtMost(4096)
        val fallbackH = maxOf(if (isPortrait) 1920 else 1080, minH).coerceAtMost(4096)
        return try {
            val list = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos
            val decoders = list.filter { info ->
                !info.isEncoder && info.supportedTypes.any { it.equals(mime, ignoreCase = true) }
            }.sortedBy { if (isSoftwareDecoder(it)) 1 else 0 }

            for (info in decoders) {
                queryCodecMaxSupportedSize(info, mime, minW, minH)?.let { return it }
            }
            fallbackW to fallbackH
        } catch (_: Throwable) {
            fallbackW to fallbackH
        }
    }

    private fun queryCodecMaxSupportedSize(
        info: MediaCodecInfo,
        mime: String,
        minW: Int,
        minH: Int
    ): Pair<Int, Int>? {
        val vc = try {
            info.getCapabilitiesForType(mime)?.videoCapabilities
        } catch (_: Throwable) {
            null
        } ?: return null

        val tiers = if (minH > minW) {
            listOf(2160 to 3840, 1440 to 2560, 1080 to 2400, 1080 to 1920)
        } else {
            listOf(3840 to 2160, 2560 to 1440, 1920 to 1080)
        }
        var foundTier: Pair<Int, Int>? = null
        for ((tw, th) in tiers) {
            if (tw >= minW && th >= minH && vc.isSizeSupported(tw, th)) {
                foundTier = tw to th
                break
            }
        }
        if (foundTier == null && vc.isSizeSupported(minW, minH)) {
            foundTier = minW to minH
        }
        if (foundTier == null) {
            val ceilW = maxOf(minW, 3840)
            val ceilH = maxOf(minH, 3840)
            val upW = vc.supportedWidths.upper.coerceIn(minW, ceilW)
            val upH = vc.supportedHeights.upper.coerceIn(minH, ceilH)
            if (vc.isSizeSupported(upW, upH)) {
                foundTier = upW to upH
            }
        }
        return foundTier?.let {
            maxOf(it.first, minW).coerceAtMost(4096) to maxOf(it.second, minH).coerceAtMost(4096)
        }
    }

    private fun isSoftwareCodecName(name: String): Boolean =
        name.startsWith("OMX.google.", ignoreCase = true) ||
            name.startsWith("c2.android.", ignoreCase = true) ||
            name.contains(".sw.", ignoreCase = true)

    private fun isSoftwareDecoder(info: MediaCodecInfo): Boolean {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            return info.isSoftwareOnly
        }
        return isSoftwareCodecName(info.name)
    }

    private fun buildFormat(
        mime: String,
        w: Int,
        h: Int,
        capW: Int,
        capH: Int,
        attempt: FormatAttempt
    ): MediaFormat = MediaFormat.createVideoFormat(mime, w, h).apply {
        if (attempt.maxCaps) {
            setInteger(MediaFormat.KEY_MAX_WIDTH, maxOf(capW, w))
            setInteger(MediaFormat.KEY_MAX_HEIGHT, maxOf(capH, h))
        }
        if (attempt.colorMetadata) {
            setInteger(MediaFormat.KEY_COLOR_STANDARD, MediaFormat.COLOR_STANDARD_BT709)
            setInteger(MediaFormat.KEY_COLOR_RANGE, MediaFormat.COLOR_RANGE_LIMITED)
        }
        if (attempt.lowLatency && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
        }
        if (attempt.operatingRate) {
            setInteger(MediaFormat.KEY_PRIORITY, 0)
            setInteger(MediaFormat.KEY_OPERATING_RATE, Short.MAX_VALUE.toInt())
        }
    }

    fun releaseQuietly(codec: MediaCodec?) {
        if (codec == null) return
        try {
            codec.stop()
        } catch (_: Throwable) {
        }
        try {
            codec.release()
        } catch (_: Throwable) {
        }
    }

    fun formatDim(fmt: MediaFormat, key: String, fallback: Int): Int {
        if (key == MediaFormat.KEY_WIDTH && fmt.containsKey("crop-left") && fmt.containsKey("crop-right")) {
            val cw = fmt.getInteger("crop-right") - fmt.getInteger("crop-left") + 1
            if (cw > 0) return cw
        }
        if (key == MediaFormat.KEY_HEIGHT && fmt.containsKey("crop-top") && fmt.containsKey("crop-bottom")) {
            val ch = fmt.getInteger("crop-bottom") - fmt.getInteger("crop-top") + 1
            if (ch > 0) return ch
        }
        return if (fmt.containsKey(key)) fmt.getInteger(key) else fallback
    }
}
