package com.cmdlink.app.rd

import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.ImageBitmap

enum class RdPreset(
    val id: String,
    val label: String,
    val detail: String,
    val maxW: Int,
    val maxH: Int,
    val maxFps: Int
) {
    ORIGINAL("original", "Original Max", "Native up to 4K 60fps lossless clarity", 3840, 2160, 60),
    AUTO("auto", "Auto Smart", "Adapts up to 1440p 60fps for your link", 2560, 1440, 60),
    CRISP("crisp", "Crisp 1440p", "Sharp 1440p text and UI priority", 2560, 1440, 30),
    SMOOTH("smooth", "Smooth 60fps", "Low-latency 1080p 60fps motion", 1920, 1080, 60),
    ECO("eco", "Low Data", "720p 30fps battery and relay saver", 1280, 720, 30);

    val longEdge: Int get() = maxOf(maxW, maxH)
    val shortEdge: Int get() = minOf(maxW, maxH)

    fun resolveLimits(isPortraitView: Boolean): Pair<Int, Int> =
        if (isPortraitView) longEdge to longEdge else longEdge to shortEdge

    companion object {
        fun fromId(id: String): RdPreset =
            entries.firstOrNull { it.id.equals(id, ignoreCase = true) } ?: AUTO
    }
}

enum class RdScaleMode(
    val id: String,
    val label: String
) {
    PHONE_FILL("phone_fill", "Phone Full"),
    AUTO_SMART("auto", "Auto"),
    BEST_FIT("fit", "Fit Desktop"),
    ORIGINAL_1_TO_1("1to1", "1:1 Pixels");

    companion object {
        fun fromId(id: String): RdScaleMode = when (id.trim().lowercase()) {
            "phone_fill", "fill" -> PHONE_FILL
            "auto" -> AUTO_SMART
            "fit" -> BEST_FIT
            "1to1" -> ORIGINAL_1_TO_1
            else -> PHONE_FILL
        }
    }
}

enum class RdOrientationPref(
    val id: String,
    val label: String
) {
    AUTO("auto", "Auto"),
    LANDSCAPE("landscape", "Landscape"),
    PORTRAIT("portrait", "Portrait");

    companion object {
        fun fromId(id: String): RdOrientationPref =
            entries.firstOrNull { it.id.equals(id, ignoreCase = true) } ?: AUTO
    }
}

enum class RdCursorMode {
    TRACKPAD,
    DIRECT_TOUCH
}

@Immutable
data class RdMonitor(
    val id: Int,
    val name: String,
    val width: Int,
    val height: Int,
    val primary: Boolean,
    val isVirtual: Boolean = false,
    val dpiPct: Int = 100
)

@Immutable
data class ClickRippleEvent(
    val id: Long,
    val normX: Int,
    val normY: Int,
    val isRightClick: Boolean
)

@Immutable
data class RdUiState(
    val connected: Boolean = false,
    val connecting: Boolean = false,
    val error: String? = null,
    val hostName: String = "",
    val hostState: String = "ok",
    val hostStateDetail: String = "",
    val encoderName: String = "",
    val activePath: String = "",
    val fps: Int = 0,
    val kbps: Int = 0,
    val videoWidth: Int = 0,
    val videoHeight: Int = 0,
    val encMs: Int = 0,
    val decodeMs: Int = 0,
    val droppedFrames: Int = 0,
    val adaptReason: String = "optimal",
    val preset: RdPreset = RdPreset.AUTO,
    val scaleMode: RdScaleMode = RdScaleMode.PHONE_FILL,
    val orientationPref: RdOrientationPref = RdOrientationPref.AUTO,
    val monitors: List<RdMonitor> = emptyList(),
    val activeMonitor: Int = 0,
    val isPaused: Boolean = false,
    val cursorMode: RdCursorMode = RdCursorMode.TRACKPAD,
    val portraitDeckEnabled: Boolean = false,
    val zoom: Float = 1.0f,
    val panX: Float = 0f,
    val panY: Float = 0f,
    val dragHoldActive: Boolean = false,
    val keyboardOpen: Boolean = false,
    val audioEnabled: Boolean = true,
    val isMeteredNetwork: Boolean = false,
    val clipboardSyncEnabled: Boolean = true,
    val privacyScreenEnabled: Boolean = false,
    val privacyScreenSupported: Boolean = true,
    val autoSizeVirtualDisplay: Boolean = true,
    val virtualDisplaySupported: Boolean = false,
    val virtualDisplayActive: Boolean = false,
    val virtualDisplayWidth: Int = 0,
    val virtualDisplayHeight: Int = 0,
    val virtualDisplayHint: String = "",
    val consentPending: Boolean = false,
    val consentTimeoutSec: Int = 30,
    val consentDeniedReason: String? = null
)

@Immutable
data class CursorOverlayState(
    val x: Int = 32767,
    val y: Int = 32767,
    val visible: Boolean = false,
    val hotX: Int = 0,
    val hotY: Int = 0,
    val shapeId: Int = 0,
    val bitmap: ImageBitmap? = null,
    val hasHostCursor: Boolean = false
)

data class CursorShapeData(
    val shapeId: Int,
    val width: Int,
    val height: Int,
    val hotX: Int,
    val hotY: Int,
    val bitmap: ImageBitmap
)
