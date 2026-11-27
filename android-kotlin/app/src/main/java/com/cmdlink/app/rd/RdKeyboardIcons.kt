package com.cmdlink.app.rd

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathBuilder
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.unit.dp

internal object RdKeyboardIcons {
    private fun strokeVec(
        name: String,
        strokeWidth: Float = 2f,
        block: PathBuilder.() -> Unit
    ): ImageVector = ImageVector.Builder(
        name = name,
        defaultWidth = 20.dp,
        defaultHeight = 20.dp,
        viewportWidth = 24f,
        viewportHeight = 24f
    ).apply {
        path(
            fill = null,
            stroke = SolidColor(Color.Black),
            strokeLineWidth = strokeWidth,
            strokeLineCap = StrokeCap.Round,
            strokeLineJoin = StrokeJoin.Round,
            pathBuilder = block
        )
    }.build()

    private fun PathBuilder.roundedBox(l: Float, t: Float, r: Float, b: Float, rad: Float) {
        moveTo(l + rad, t)
        lineTo(r - rad, t); arcTo(rad, rad, 0f, false, true, r, t + rad)
        lineTo(r, b - rad); arcTo(rad, rad, 0f, false, true, r - rad, b)
        lineTo(l + rad, b); arcTo(rad, rad, 0f, false, true, l, b - rad)
        lineTo(l, t + rad); arcTo(rad, rad, 0f, false, true, l + rad, t)
        close()
    }

    val WinLogo: ImageVector by lazy {
        ImageVector.Builder(
            name = "RdWinLogo", defaultWidth = 20.dp, defaultHeight = 20.dp, viewportWidth = 24f, viewportHeight = 24f
        ).apply {
            path(fill = SolidColor(Color.Black)) {
                moveTo(3.5f, 3.5f); lineTo(11.1f, 3.5f); lineTo(11.1f, 11.1f); lineTo(3.5f, 11.1f); close()
                moveTo(12.9f, 3.5f); lineTo(20.5f, 3.5f); lineTo(20.5f, 11.1f); lineTo(12.9f, 11.1f); close()
                moveTo(3.5f, 12.9f); lineTo(11.1f, 12.9f); lineTo(11.1f, 20.5f); lineTo(3.5f, 20.5f); close()
                moveTo(12.9f, 12.9f); lineTo(20.5f, 12.9f); lineTo(20.5f, 20.5f); lineTo(12.9f, 20.5f); close()
            }
        }.build()
    }

    val BackspaceKey: ImageVector by lazy {
        strokeVec("RdBackspaceKey", 1.9f) {
            moveTo(9f, 6f); lineTo(20f, 6f); lineTo(20f, 18f); lineTo(9f, 18f); lineTo(3.5f, 12f); close()
            moveTo(12.2f, 9.6f); lineTo(16.6f, 14.4f)
            moveTo(16.6f, 9.6f); lineTo(12.2f, 14.4f)
        }
    }

    val ReturnKey: ImageVector by lazy {
        strokeVec("RdReturnKey", 2f) {
            moveTo(18.5f, 6f); lineTo(18.5f, 13.5f); lineTo(6f, 13.5f)
            moveTo(10f, 9.5f); lineTo(6f, 13.5f); lineTo(10f, 17.5f)
        }
    }

    val RightClickMouse: ImageVector by lazy {
        ImageVector.Builder(
            name = "RdRightClickMouse", defaultWidth = 20.dp, defaultHeight = 20.dp, viewportWidth = 24f, viewportHeight = 24f
        ).apply {
            path(fill = SolidColor(Color.Black)) {
                moveTo(12f, 3f); lineTo(12.2f, 3f); arcTo(5.8f, 5.8f, 0f, false, true, 18f, 8.8f)
                lineTo(18f, 10.5f); lineTo(12f, 10.5f); close()
            }
            path(
                fill = null, stroke = SolidColor(Color.Black), strokeLineWidth = 1.9f,
                strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round
            ) {
                roundedBox(6f, 3f, 18f, 21f, 5.8f)
                moveTo(6f, 10.5f); lineTo(18f, 10.5f)
                moveTo(12f, 3f); lineTo(12f, 10.5f)
            }
        }.build()
    }

    val ScreenshotCam: ImageVector by lazy {
        strokeVec("RdScreenshotCam", 1.85f) {
            moveTo(3f, 7.5f); lineTo(3f, 4.5f); lineTo(6.5f, 4.5f)
            moveTo(17.5f, 4.5f); lineTo(21f, 4.5f); lineTo(21f, 7.5f)
            moveTo(3f, 16.5f); lineTo(3f, 19.5f); lineTo(6.5f, 19.5f)
            moveTo(17.5f, 19.5f); lineTo(21f, 19.5f); lineTo(21f, 16.5f)
            roundedBox(6f, 8.5f, 18f, 16.5f, 1.5f)
            moveTo(12f, 10.3f); arcTo(2.2f, 2.2f, 0f, true, true, 11.99f, 10.3f)
            moveTo(9.5f, 8.5f); lineTo(10.5f, 6.8f); lineTo(13.5f, 6.8f); lineTo(14.5f, 8.5f)
        }
    }

    val KeypadGrid: ImageVector by lazy {
        strokeVec("RdKeypadGrid", 1.9f) {
            roundedBox(4.5f, 4.5f, 10.4f, 10.4f, 1.4f)
            roundedBox(13.6f, 4.5f, 19.5f, 10.4f, 1.4f)
            roundedBox(4.5f, 13.6f, 10.4f, 19.5f, 1.4f)
            roundedBox(13.6f, 13.6f, 19.5f, 19.5f, 1.4f)
        }
    }

    val KeyboardHide: ImageVector by lazy {
        strokeVec("RdKeyboardHide", 1.85f) {
            roundedBox(3f, 4f, 21f, 14f, 1.8f)
            moveTo(6.5f, 7.5f); lineTo(7.5f, 7.5f)
            moveTo(10.2f, 7.5f); lineTo(11.2f, 7.5f)
            moveTo(13.8f, 7.5f); lineTo(14.8f, 7.5f)
            moveTo(17f, 7.5f); lineTo(17.6f, 7.5f)
            moveTo(8f, 11f); lineTo(16f, 11f)
            moveTo(8.5f, 17.5f); lineTo(12f, 21f); lineTo(15.5f, 17.5f)
        }
    }

    val ArrowUp: ImageVector by lazy {
        strokeVec("RdArrowUp", 2.1f) {
            moveTo(12f, 18.5f); lineTo(12f, 5.5f)
            moveTo(7f, 10.5f); lineTo(12f, 5.5f); lineTo(17f, 10.5f)
        }
    }

    val ArrowDown: ImageVector by lazy {
        strokeVec("RdArrowDown", 2.1f) {
            moveTo(12f, 5.5f); lineTo(12f, 18.5f)
            moveTo(7f, 13.5f); lineTo(12f, 18.5f); lineTo(17f, 13.5f)
        }
    }

    val ArrowLeft: ImageVector by lazy {
        strokeVec("RdArrowLeft", 2.1f) {
            moveTo(18.5f, 12f); lineTo(5.5f, 12f)
            moveTo(10.5f, 7f); lineTo(5.5f, 12f); lineTo(10.5f, 17f)
        }
    }

    val ArrowRight: ImageVector by lazy {
        strokeVec("RdArrowRight", 2.1f) {
            moveTo(5.5f, 12f); lineTo(18.5f, 12f)
            moveTo(13.5f, 7f); lineTo(18.5f, 12f); lineTo(13.5f, 17f)
        }
    }
}
