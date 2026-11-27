package com.cmdlink.app.rd

import kotlin.math.abs
import kotlin.math.min
import kotlin.math.roundToInt

internal data class StageGeometry(
    val boxW: Float,
    val boxH: Float,
    val videoWidth: Int,
    val videoHeight: Int,
    val baseW: Float,
    val baseH: Float,
    val zoom: Float,
    val panX: Float,
    val panY: Float,
    val minPanX: Float,
    val maxPanX: Float,
    val minPanY: Float,
    val maxPanY: Float,
    val vidDispW: Float,
    val vidDispH: Float,
    val vidLeft: Float,
    val vidTop: Float,
    val topSafeInsetPx: Float = 0f,
    val bottomSafeInsetPx: Float = 0f
) {
    val canPanX: Boolean get() = (maxPanX - minPanX) > 0.5f
    val canPanY: Boolean get() = (maxPanY - minPanY) > 0.5f
}

internal object RdStageMath {
    const val MIN_ZOOM: Float = 1.0f
    const val MAX_ZOOM: Float = 8.0f
    private const val EDGE_MARGIN_FRACTION: Float = 0.15f

    fun resolveEffectiveScaleMode(
        boxW: Float,
        boxH: Float,
        scaleMode: RdScaleMode,
        videoWidth: Int = 0,
        videoHeight: Int = 0
    ): RdScaleMode {
        if (scaleMode != RdScaleMode.AUTO_SMART) return scaleMode
        if (videoWidth > 0 && videoHeight > 0 && boxW > 1f && boxH > 1f) {
            val sameOrientation = (boxH > boxW) == (videoHeight > videoWidth)
            if (sameOrientation) {
                val boxAspect = boxW / boxH
                val vidAspect = videoWidth.toFloat() / videoHeight.toFloat()
                val relDiff = abs(boxAspect - vidAspect) / maxOf(boxAspect, vidAspect)
                if (relDiff <= 0.25f) return RdScaleMode.BEST_FIT
            }
        }
        return if (boxH > boxW) RdScaleMode.PHONE_FILL else RdScaleMode.BEST_FIT
    }

    fun computeBaseSize(
        boxW: Float,
        boxH: Float,
        videoWidth: Int,
        videoHeight: Int,
        scaleMode: RdScaleMode
    ): Pair<Float, Float> {
        val safeW = boxW.coerceAtLeast(1f)
        val safeH = boxH.coerceAtLeast(1f)
        val hasStream = videoWidth > 0 && videoHeight > 0
        val vw = if (hasStream) videoWidth.toFloat() else 16f
        val vh = if (hasStream) videoHeight.toFloat() else 9f
        val effective = resolveEffectiveScaleMode(safeW, safeH, scaleMode, videoWidth, videoHeight)
        val scale = when (effective) {
            RdScaleMode.PHONE_FILL -> maxOf(safeW / vw, safeH / vh)
            RdScaleMode.AUTO_SMART, RdScaleMode.BEST_FIT -> min(safeW / vw, safeH / vh)
            RdScaleMode.ORIGINAL_1_TO_1 -> if (hasStream) 1f else min(safeW / vw, safeH / vh)
        }
        return (vw * scale).coerceAtLeast(1f) to (vh * scale).coerceAtLeast(1f)
    }

    fun computeStageGeometry(
        boxW: Float,
        boxH: Float,
        videoWidth: Int,
        videoHeight: Int,
        scaleMode: RdScaleMode,
        zoom: Float,
        panX: Float,
        panY: Float,
        topSafeInsetPx: Float = 0f,
        bottomSafeInsetPx: Float = 0f
    ): StageGeometry {
        val safeW = boxW.coerceAtLeast(1f)
        val safeH = boxH.coerceAtLeast(1f)
        val safeTopInset = topSafeInsetPx.coerceIn(0f, safeH * 0.35f)
        val safeBottomInset = bottomSafeInsetPx.coerceIn(0f, (safeH - safeTopInset - 1f).coerceAtLeast(0f))
        val (baseW, baseH) = computeBaseSize(safeW, safeH, videoWidth, videoHeight, scaleMode)
        val z = zoom.coerceIn(MIN_ZOOM, MAX_ZOOM)
        val vidDispW = baseW * z
        val vidDispH = baseH * z

        val halfPanX = maxOf(0f, (vidDispW - safeW) * 0.5f)
        val minPanX = -halfPanX
        val maxPanX = halfPanX
        val cPanX = if (halfPanX <= 0.25f) 0f else panX.coerceIn(minPanX, maxPanX)
        val vidLeft = (safeW - vidDispW) * 0.5f + cPanX

        val visTop = safeTopInset
        val visBottom = (safeH - safeBottomInset).coerceAtLeast(visTop + 1f)
        val visH = visBottom - visTop
        val baseTop = (safeH - vidDispH) * 0.5f

        val minPanY: Float
        val maxPanY: Float
        val cPanY: Float
        val vidTop: Float

        if (vidDispH <= visH) {
            minPanY = 0f
            maxPanY = 0f
            cPanY = 0f
            vidTop = if (safeBottomInset > 0.5f) visTop + (visH - vidDispH) * 0.5f else baseTop
        } else {
            val minVidTop = visBottom - vidDispH
            val maxVidTop = if (vidDispH > safeH + 1f) visTop else baseTop.coerceAtMost(visTop)
            minPanY = minOf(0f, minVidTop - baseTop)
            maxPanY = maxOf(minPanY, maxVidTop - baseTop)
            cPanY = if ((maxPanY - minPanY) <= 0.5f) 0f else panY.coerceIn(minPanY, maxPanY)
            vidTop = baseTop + cPanY
        }

        return StageGeometry(
            boxW = safeW,
            boxH = safeH,
            videoWidth = videoWidth,
            videoHeight = videoHeight,
            baseW = baseW,
            baseH = baseH,
            zoom = z,
            panX = cPanX,
            panY = cPanY,
            minPanX = minPanX,
            maxPanX = maxPanX,
            minPanY = minPanY,
            maxPanY = maxPanY,
            vidDispW = vidDispW,
            vidDispH = vidDispH,
            vidLeft = vidLeft,
            vidTop = vidTop,
            topSafeInsetPx = safeTopInset,
            bottomSafeInsetPx = safeBottomInset
        )
    }

    fun normToStage(normX: Int, normY: Int, geom: StageGeometry): Pair<Float, Float> {
        val ux = normX.coerceIn(0, 65535) / 65535f
        val uy = normY.coerceIn(0, 65535) / 65535f
        val fx = if (geom.videoWidth > 1) {
            ((ux * (geom.videoWidth - 1).toFloat()) + 0.5f) / geom.videoWidth.toFloat()
        } else {
            ux
        }
        val fy = if (geom.videoHeight > 1) {
            ((uy * (geom.videoHeight - 1).toFloat()) + 0.5f) / geom.videoHeight.toFloat()
        } else {
            uy
        }
        return (geom.vidLeft + fx * geom.vidDispW) to (geom.vidTop + fy * geom.vidDispH)
    }

    fun mapTouchToNorm(posX: Float, posY: Float, geom: StageGeometry): Pair<Int, Int> {
        val fx = (posX - geom.vidLeft) / geom.vidDispW.coerceAtLeast(1f)
        val fy = (posY - geom.vidTop) / geom.vidDispH.coerceAtLeast(1f)
        val ux = if (geom.videoWidth > 1) {
            (fx * geom.videoWidth.toFloat() - 0.5f) / (geom.videoWidth - 1).toFloat()
        } else {
            fx
        }
        val uy = if (geom.videoHeight > 1) {
            (fy * geom.videoHeight.toFloat() - 0.5f) / (geom.videoHeight - 1).toFloat()
        } else {
            fy
        }
        val nx = (ux * 65535f).roundToInt().coerceIn(0, 65535)
        val ny = (uy * 65535f).roundToInt().coerceIn(0, 65535)
        return nx to ny
    }

    fun computeFramingPanForNorm(normX: Int, normY: Int, geom: StageGeometry): Pair<Float, Float> {
        val (curStageX, curStageY) = normToStage(normX, normY, geom)
        val visTop = geom.topSafeInsetPx.coerceIn(0f, geom.boxH * 0.35f)
        val visBottom = (geom.boxH - geom.bottomSafeInsetPx).coerceAtLeast(visTop + 1f)
        val targetCenterX = geom.boxW * 0.5f
        val targetCenterY = visTop + (visBottom - visTop) * 0.5f
        val targetX = if (geom.canPanX) {
            (geom.panX + (targetCenterX - curStageX)).coerceIn(geom.minPanX, geom.maxPanX)
        } else {
            geom.panX
        }
        val targetY = if (geom.canPanY) {
            (geom.panY + (targetCenterY - curStageY)).coerceIn(geom.minPanY, geom.maxPanY)
        } else {
            geom.panY
        }
        return targetX to targetY
    }

    fun computeAutoPanTarget(normX: Int, normY: Int, geom: StageGeometry): Pair<Float, Float>? {
        if (geom.boxW <= 1f || geom.boxH <= 1f || geom.baseW <= 1f || geom.baseH <= 1f) return null
        if (!geom.canPanX && !geom.canPanY) return null

        val (cursorX, cursorY) = normToStage(normX, normY, geom)
        val marginX = geom.boxW * EDGE_MARGIN_FRACTION
        val visTop = geom.topSafeInsetPx.coerceIn(0f, geom.boxH * 0.35f)
        val visBottom = (geom.boxH - geom.bottomSafeInsetPx).coerceAtLeast(visTop + 1f)
        val visH = (visBottom - visTop).coerceAtLeast(1f)
        val marginY = (visH * EDGE_MARGIN_FRACTION).coerceAtLeast(minOf(visH * 0.25f, 36f))
        val topBound = visTop + marginY
        val bottomBound = visBottom - marginY

        val deltaX = when {
            !geom.canPanX -> 0f
            cursorX < marginX -> marginX - cursorX
            cursorX > geom.boxW - marginX -> (geom.boxW - marginX) - cursorX
            else -> 0f
        }
        val deltaY = when {
            !geom.canPanY -> 0f
            cursorY < topBound -> topBound - cursorY
            cursorY > bottomBound -> bottomBound - cursorY
            else -> 0f
        }
        if (deltaX == 0f && deltaY == 0f) return null

        val targetX = if (!geom.canPanX) geom.panX else (geom.panX + deltaX).coerceIn(geom.minPanX, geom.maxPanX)
        val targetY = if (!geom.canPanY) geom.panY else (geom.panY + deltaY).coerceIn(geom.minPanY, geom.maxPanY)
        if (abs(targetX - geom.panX) < 0.25f && abs(targetY - geom.panY) < 0.25f) return null
        return targetX to targetY
    }

    fun clampStateZoomPan(
        boxW: Float,
        boxH: Float,
        st: RdUiState,
        zoom: Float,
        panX: Float,
        panY: Float,
        topInset: Float,
        bottomInset: Float
    ): Triple<Float, Float, Float> {
        val g = computeStageGeometry(boxW, boxH, st.videoWidth, st.videoHeight, st.scaleMode, zoom, panX, panY, topInset, bottomInset)
        return Triple(g.zoom, g.panX, g.panY)
    }

    fun computeModeSwitchPan(
        boxW: Float,
        boxH: Float,
        st: RdUiState,
        mode: RdScaleMode,
        cursor: CursorOverlayState,
        topInset: Float,
        bottomInset: Float
    ): Pair<Float, Float> {
        val g = computeStageGeometry(boxW, boxH, st.videoWidth, st.videoHeight, mode, st.zoom, st.panX, st.panY, topInset, bottomInset)
        val eff = resolveEffectiveScaleMode(boxW, boxH, mode, st.videoWidth, st.videoHeight)
        if (eff == RdScaleMode.PHONE_FILL && boxH > boxW && st.zoom <= 1.02f && st.videoWidth > 0) {
            val (tx, ty) = if (cursor.hasHostCursor && cursor.visible) (cursor.x to cursor.y) else (0 to 0)
            return computeFramingPanForNorm(tx, ty, g)
        }
        return g.panX to g.panY
    }

    fun computePortraitInitialFraming(
        boxW: Float,
        boxH: Float,
        st: RdUiState,
        cursor: CursorOverlayState,
        topInset: Float,
        bottomInset: Float
    ): Pair<Float, Float>? {
        if (st.videoWidth <= 0 || st.videoHeight <= 0 || boxW <= 1f || boxH <= 1f || st.zoom > 1.02f) return null
        val eff = resolveEffectiveScaleMode(boxW, boxH, st.scaleMode, st.videoWidth, st.videoHeight)
        if (eff != RdScaleMode.PHONE_FILL || boxH <= boxW) return null
        val g = computeStageGeometry(boxW, boxH, st.videoWidth, st.videoHeight, st.scaleMode, st.zoom, st.panX, st.panY, topInset, bottomInset)
        if (!g.canPanX && !g.canPanY) return null
        val (tx, ty) = if (cursor.hasHostCursor && cursor.visible) (cursor.x to cursor.y) else (0 to 0)
        return computeFramingPanForNorm(tx, ty, g)
    }
}
