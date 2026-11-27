package com.cmdlink.app.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathBuilder
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.unit.dp

/**
 * Hand-crafted minimal geometric vector icons tailored for CmdLink.
 * Avoids bundling 15MB+ material-icons-extended library to keep APK tiny.
 */
object CmdIcons {
    private fun strokeIcon(
        name: String,
        width: Float = 2f,
        fill: Boolean = false,
        block: PathBuilder.() -> Unit
    ): ImageVector = ImageVector.Builder(
        name = name, defaultWidth = 20.dp, defaultHeight = 20.dp, viewportWidth = 24f, viewportHeight = 24f
    ).apply {
        path(
            fill = if (fill) SolidColor(Color.Black) else null,
            stroke = SolidColor(Color.Black),
            strokeLineWidth = width,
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

    private fun PathBuilder.circleOutline(cx: Float, cy: Float, r: Float) {
        moveTo(cx - r, cy)
        arcTo(r, r, 0f, false, true, cx + r, cy)
        arcTo(r, r, 0f, false, true, cx - r, cy)
        close()
    }

    val Terminal: ImageVector by lazy {
        strokeIcon("Terminal") {
            moveTo(4f, 6f); lineTo(10f, 12f); lineTo(4f, 18f)
            moveTo(12f, 18f); lineTo(20f, 18f)
        }
    }

    val Plus: ImageVector by lazy {
        strokeIcon("Plus", 2.2f) {
            moveTo(12f, 5f); lineTo(12f, 19f); moveTo(5f, 12f); lineTo(19f, 12f)
        }
    }

    val Refresh: ImageVector by lazy {
        strokeIcon("Refresh") {
            moveTo(20f, 12f); arcTo(8f, 8f, 0f, true, true, 17.6f, 6.3f)
            moveTo(20f, 4f); lineTo(20f, 8.5f); lineTo(15.5f, 8.5f)
        }
    }

    val Back: ImageVector by lazy {
        strokeIcon("Back", 2.2f) { moveTo(15f, 5f); lineTo(8f, 12f); lineTo(15f, 19f) }
    }

    val ChevronRight: ImageVector by lazy {
        strokeIcon("ChevronRight", 2f) { moveTo(9f, 6f); lineTo(15f, 12f); lineTo(9f, 18f) }
    }

    val Send: ImageVector by lazy {
        strokeIcon("Send") {
            moveTo(4f, 12f); lineTo(20f, 12f); moveTo(14f, 6f); lineTo(20f, 12f); lineTo(14f, 18f)
        }
    }

    val Close: ImageVector by lazy {
        strokeIcon("Close") { moveTo(6f, 6f); lineTo(18f, 18f); moveTo(18f, 6f); lineTo(6f, 18f) }
    }

    val WindowFocus: ImageVector by lazy {
        strokeIcon("WindowFocus", 1.9f) {
            moveTo(4f, 6f); lineTo(20f, 6f); lineTo(20f, 18f); lineTo(4f, 18f); close()
            moveTo(4f, 10f); lineTo(20f, 10f)
        }
    }

    val Disconnect: ImageVector by lazy {
        strokeIcon("Disconnect") {
            moveTo(10f, 17f); lineTo(5f, 12f); lineTo(10f, 7f); moveTo(5f, 12f); lineTo(15f, 12f)
            moveTo(15f, 5f); lineTo(19f, 5f); lineTo(19f, 19f); lineTo(15f, 19f)
        }
    }

    val WifiScan: ImageVector by lazy {
        strokeIcon("WifiScan") {
            moveTo(5f, 10f); arcTo(10f, 10f, 0f, false, true, 19f, 10f)
            moveTo(8.5f, 13.5f); arcTo(5f, 5f, 0f, false, true, 15.5f, 13.5f)
            moveTo(12f, 17.5f); lineTo(12f, 17.6f)
        }
    }

    val Sun: ImageVector by lazy {
        strokeIcon("Sun", 1.9f) {
            moveTo(12f, 8f); arcTo(4f, 4f, 0f, true, true, 11.99f, 8f)
            moveTo(12f, 3f); lineTo(12f, 5f); moveTo(12f, 19f); lineTo(12f, 21f)
            moveTo(3f, 12f); lineTo(5f, 12f); moveTo(19f, 12f); lineTo(21f, 12f)
            moveTo(5.6f, 5.6f); lineTo(7.1f, 7.1f); moveTo(16.9f, 16.9f); lineTo(18.4f, 18.4f)
            moveTo(18.4f, 5.6f); lineTo(16.9f, 7.1f); moveTo(7.1f, 16.9f); lineTo(5.6f, 18.4f)
        }
    }

    val Moon: ImageVector by lazy {
        strokeIcon("Moon") {
            moveTo(19.5f, 14.5f); arcTo(7.5f, 7.5f, 0f, true, true, 9.5f, 4.5f)
            arcTo(6f, 6f, 0f, false, false, 19.5f, 14.5f); close()
        }
    }

    val More: ImageVector by lazy {
        strokeIcon("More", 2.6f) {
            moveTo(12f, 5.5f); lineTo(12f, 5.6f); moveTo(12f, 12f); lineTo(12f, 12.1f); moveTo(12f, 18.5f); lineTo(12f, 18.6f)
        }
    }

    val StopSquare: ImageVector by lazy {
        strokeIcon("StopSquare") { moveTo(6f, 6f); lineTo(18f, 6f); lineTo(18f, 18f); lineTo(6f, 18f); close() }
    }

    val Pin: ImageVector by lazy {
        strokeIcon("Pin", 1.9f) {
            moveTo(9f, 4f); lineTo(15f, 4f); moveTo(10f, 4f); lineTo(10f, 10f); lineTo(7f, 13f)
            lineTo(17f, 13f); lineTo(14f, 10f); lineTo(14f, 4f); moveTo(12f, 13f); lineTo(12f, 20f)
        }
    }

    val QrScan: ImageVector by lazy {
        strokeIcon("QrScan") {
            moveTo(4f, 8f); lineTo(4f, 4f); lineTo(8f, 4f); moveTo(16f, 4f); lineTo(20f, 4f); lineTo(20f, 8f)
            moveTo(20f, 16f); lineTo(20f, 20f); lineTo(16f, 20f); moveTo(8f, 20f); lineTo(4f, 20f); lineTo(4f, 16f)
            moveTo(8f, 12f); lineTo(16f, 12f); moveTo(9f, 8.5f); lineTo(11f, 8.5f); moveTo(13f, 15.5f); lineTo(15f, 15.5f)
        }
    }

    val LinkPaste: ImageVector by lazy {
        strokeIcon("LinkPaste") {
            moveTo(10f, 14f); lineTo(14f, 10f)
            moveTo(7f, 11f); lineTo(5.5f, 12.5f); arcTo(3.5f, 3.5f, 0f, false, false, 10.5f, 17.5f); lineTo(12f, 16f)
            moveTo(17f, 13f); lineTo(18.5f, 11.5f); arcTo(3.5f, 3.5f, 0f, false, false, 13.5f, 6.5f); lineTo(12f, 8f)
        }
    }

    val Laptop: ImageVector by lazy {
        strokeIcon("Laptop", 1.9f) {
            moveTo(5f, 6f); lineTo(19f, 6f); lineTo(19f, 15f); lineTo(5f, 15f); close()
            moveTo(3f, 18f); lineTo(21f, 18f)
        }
    }

    val ChevronDown: ImageVector by lazy {
        strokeIcon("ChevronDown") { moveTo(6f, 9f); lineTo(12f, 15f); lineTo(18f, 9f) }
    }

    val Folder: ImageVector by lazy {
        strokeIcon("Folder", 1.9f) {
            moveTo(3f, 6f); lineTo(9.5f, 6f); lineTo(11.5f, 8.5f); lineTo(21f, 8.5f); lineTo(21f, 18.5f); lineTo(3f, 18.5f); close()
        }
    }

    val FileCode: ImageVector by lazy {
        strokeIcon("FileCode", 1.9f) {
            moveTo(6f, 3f); lineTo(14f, 3f); lineTo(18f, 7f); lineTo(18f, 21f); lineTo(6f, 21f); close()
            moveTo(14f, 3f); lineTo(14f, 7f); lineTo(18f, 7f)
            moveTo(10.5f, 12f); lineTo(8.5f, 14f); lineTo(10.5f, 16f); moveTo(13.5f, 12f); lineTo(15.5f, 14f); lineTo(13.5f, 16f)
        }
    }

    val FileDoc: ImageVector by lazy {
        strokeIcon("FileDoc", 1.9f) {
            moveTo(6f, 3f); lineTo(14f, 3f); lineTo(18f, 7f); lineTo(18f, 21f); lineTo(6f, 21f); close()
            moveTo(14f, 3f); lineTo(14f, 7f); lineTo(18f, 7f)
            moveTo(9f, 12f); lineTo(15f, 12f); moveTo(9f, 15.5f); lineTo(15f, 15.5f)
        }
    }

    val FileArchive: ImageVector by lazy {
        strokeIcon("FileArchive", 1.9f) {
            moveTo(6f, 3f); lineTo(14f, 3f); lineTo(18f, 7f); lineTo(18f, 21f); lineTo(6f, 21f); close()
            moveTo(11f, 6f); lineTo(12.5f, 6f); moveTo(11f, 9.5f); lineTo(12.5f, 9.5f); moveTo(11f, 13f); lineTo(12.5f, 13f)
            moveTo(10f, 15.5f); lineTo(14f, 15.5f); lineTo(14f, 18.5f); lineTo(10f, 18.5f); close()
        }
    }

    val FileGeneric: ImageVector by lazy {
        strokeIcon("FileGeneric", 1.9f) {
            moveTo(6f, 3f); lineTo(14f, 3f); lineTo(18f, 7f); lineTo(18f, 21f); lineTo(6f, 21f); close()
            moveTo(14f, 3f); lineTo(14f, 7f); lineTo(18f, 7f)
        }
    }

    val Star: ImageVector by lazy {
        strokeIcon("Star", 1.8f, fill = false) {
            moveTo(12f, 3.5f); lineTo(14.6f, 8.8f); lineTo(20.5f, 9.6f); lineTo(16.2f, 13.7f)
            lineTo(17.2f, 19.5f); lineTo(12f, 16.8f); lineTo(6.8f, 19.5f); lineTo(7.8f, 13.7f)
            lineTo(3.5f, 9.6f); lineTo(9.4f, 8.8f); close()
        }
    }

    val StarFilled: ImageVector by lazy {
        strokeIcon("StarFilled", 1.4f, fill = true) {
            moveTo(12f, 3.5f); lineTo(14.6f, 8.8f); lineTo(20.5f, 9.6f); lineTo(16.2f, 13.7f)
            lineTo(17.2f, 19.5f); lineTo(12f, 16.8f); lineTo(6.8f, 19.5f); lineTo(7.8f, 13.7f)
            lineTo(3.5f, 9.6f); lineTo(9.4f, 8.8f); close()
        }
    }

    val Copy: ImageVector by lazy {
        strokeIcon("Copy", 1.9f) {
            moveTo(9f, 9f); lineTo(19f, 9f); lineTo(19f, 20f); lineTo(9f, 20f); close()
            moveTo(15f, 9f); lineTo(15f, 5f); lineTo(5f, 5f); lineTo(5f, 16f); lineTo(9f, 16f)
        }
    }

    val Edit: ImageVector by lazy {
        strokeIcon("Edit", 1.9f) {
            moveTo(14.5f, 5.5f); lineTo(18.5f, 9.5f); lineTo(9f, 19f); lineTo(5f, 19f); lineTo(5f, 15f); close()
            moveTo(12.5f, 7.5f); lineTo(16.5f, 11.5f)
        }
    }

    val Trash: ImageVector by lazy {
        strokeIcon("Trash", 1.9f) {
            moveTo(4.5f, 6.5f); lineTo(19.5f, 6.5f); moveTo(9f, 6.5f); lineTo(9.8f, 4f); lineTo(14.2f, 4f); lineTo(15f, 6.5f)
            moveTo(7f, 6.5f); lineTo(7.8f, 19.5f); lineTo(16.2f, 19.5f); lineTo(17f, 6.5f)
            moveTo(10.5f, 10.5f); lineTo(10.5f, 16f); moveTo(13.5f, 10.5f); lineTo(13.5f, 16f)
        }
    }

    val Search: ImageVector by lazy {
        strokeIcon("Search", 2f) {
            moveTo(10.5f, 4.5f); arcTo(6f, 6f, 0f, true, true, 10.49f, 4.5f); moveTo(15f, 15f); lineTo(19.5f, 19.5f)
        }
    }

    val Sort: ImageVector by lazy {
        strokeIcon("Sort", 2f) {
            moveTo(4f, 7f); lineTo(14f, 7f); moveTo(4f, 12f); lineTo(11f, 12f); moveTo(4f, 17f); lineTo(8f, 17f)
            moveTo(17f, 6f); lineTo(17f, 18f); moveTo(14.5f, 15.5f); lineTo(17f, 18f); lineTo(19.5f, 15.5f)
        }
    }

    val Shield: ImageVector by lazy {
        strokeIcon("Shield", 1.9f) {
            moveTo(12f, 3.5f); lineTo(19f, 6.5f); lineTo(19f, 12f)
            arcTo(8.5f, 8.5f, 0f, false, true, 12f, 20.5f)
            arcTo(8.5f, 8.5f, 0f, false, true, 5f, 12f); lineTo(5f, 6.5f); close()
        }
    }

    val Group: ImageVector by lazy {
        strokeIcon("Group", 1.9f) {
            moveTo(9f, 8f); arcTo(2.5f, 2.5f, 0f, true, true, 8.99f, 8f)
            moveTo(4.5f, 18f); arcTo(4.5f, 4.5f, 0f, false, true, 13.5f, 18f)
            moveTo(16f, 9f); arcTo(2f, 2f, 0f, true, true, 15.99f, 9f)
            moveTo(15.5f, 14f); arcTo(4f, 4f, 0f, false, true, 20f, 18f)
        }
    }

    val IrohMesh: ImageVector by lazy {
        strokeIcon("IrohMesh", 1.9f) {
            moveTo(6f, 5f); arcTo(2f, 2f, 0f, true, true, 5.99f, 5f)
            moveTo(18f, 5f); arcTo(2f, 2f, 0f, true, true, 17.99f, 5f)
            moveTo(12f, 16f); arcTo(2f, 2f, 0f, true, true, 11.99f, 16f)
            moveTo(7.8f, 7f); lineTo(16.2f, 7f); moveTo(6.8f, 8.6f); lineTo(10.8f, 16.3f); moveTo(17.2f, 8.6f); lineTo(13.2f, 16.3f)
        }
    }

    val Drive: ImageVector by lazy {
        strokeIcon("Drive", 1.9f) {
            moveTo(4f, 7f); lineTo(20f, 7f); lineTo(20f, 17f); lineTo(4f, 17f); close()
            moveTo(4f, 13f); lineTo(20f, 13f); moveTo(16.5f, 15f); lineTo(17.5f, 15f)
        }
    }

    val Upload: ImageVector by lazy {
        strokeIcon("Upload", 2f) {
            moveTo(12f, 16f); lineTo(12f, 4f); moveTo(7.5f, 8.5f); lineTo(12f, 4f); lineTo(16.5f, 8.5f)
            moveTo(4f, 16.5f); lineTo(4f, 20f); lineTo(20f, 20f); lineTo(20f, 16.5f)
        }
    }

    val Download: ImageVector by lazy {
        strokeIcon("Download", 2f) {
            moveTo(12f, 4f); lineTo(12f, 16f); moveTo(7.5f, 11.5f); lineTo(12f, 16f); lineTo(16.5f, 11.5f)
            moveTo(4f, 16.5f); lineTo(4f, 20f); lineTo(20f, 20f); lineTo(20f, 16.5f)
        }
    }

    val Monitor: ImageVector by lazy {
        strokeIcon("Monitor", 1.9f) {
            moveTo(3f, 5f); lineTo(21f, 5f); lineTo(21f, 16f); lineTo(3f, 16f); close()
            moveTo(12f, 16f); lineTo(12f, 20f); moveTo(8f, 20f); lineTo(16f, 20f)
        }
    }

    val Hub: ImageVector by lazy {
        strokeIcon("Hub", 1.9f) {
            moveTo(4f, 4f); lineTo(10f, 4f); lineTo(10f, 10f); lineTo(4f, 10f); close()
            moveTo(14f, 4f); lineTo(20f, 4f); lineTo(20f, 10f); lineTo(14f, 10f); close()
            moveTo(4f, 14f); lineTo(10f, 14f); lineTo(10f, 20f); lineTo(4f, 20f); close()
            moveTo(14f, 14f); lineTo(20f, 14f); lineTo(20f, 20f); lineTo(14f, 20f); close()
        }
    }

    val RotateScreen: ImageVector by lazy {
        strokeIcon("RotateScreen", 1.9f) {
            moveTo(19.5f, 8f); arcTo(8.5f, 8.5f, 0f, false, false, 7f, 4.8f)
            moveTo(19.5f, 4.5f); lineTo(19.5f, 8f); lineTo(16f, 8f)
            moveTo(4.5f, 16f); arcTo(8.5f, 8.5f, 0f, false, false, 17f, 19.2f)
            moveTo(4.5f, 19.5f); lineTo(4.5f, 16f); lineTo(8f, 16f)
            moveTo(8f, 9.5f); lineTo(16f, 9.5f); lineTo(16f, 14.5f); lineTo(8f, 14.5f); close()
        }
    }

    val FitScale: ImageVector by lazy {
        strokeIcon("FitScale", 1.9f) {
            moveTo(4f, 8.5f); lineTo(4f, 4f); lineTo(8.5f, 4f); moveTo(15.5f, 4f); lineTo(20f, 4f); lineTo(20f, 8.5f)
            moveTo(20f, 15.5f); lineTo(20f, 20f); lineTo(15.5f, 20f); moveTo(8.5f, 20f); lineTo(4f, 20f); lineTo(4f, 15.5f)
            moveTo(8f, 8.5f); lineTo(16f, 8.5f); lineTo(16f, 15.5f); lineTo(8f, 15.5f); close()
        }
    }

    val GestureTap: ImageVector by lazy {
        strokeIcon("GestureTap", 1.9f) {
            moveTo(12f, 7f); arcTo(2.5f, 2.5f, 0f, true, true, 11.99f, 7f)
            moveTo(6.5f, 10f); arcTo(5.5f, 5.5f, 0f, false, true, 17.5f, 10f)
            moveTo(12f, 12f); lineTo(12f, 20f); moveTo(8.5f, 20f); lineTo(15.5f, 20f)
        }
    }

    val ArrowLeft: ImageVector by lazy {
        strokeIcon("ArrowLeft", 2f) {
            moveTo(19f, 12f); lineTo(5f, 12f); moveTo(11f, 6f); lineTo(5f, 12f); lineTo(11f, 18f)
        }
    }

    val ExternalOpen: ImageVector by lazy {
        strokeIcon("ExternalOpen", 1.9f) {
            moveTo(14f, 4f); lineTo(20f, 4f); lineTo(20f, 10f); moveTo(10f, 14f); lineTo(20f, 4f)
            moveTo(18f, 13.5f); lineTo(18f, 20f); lineTo(4f, 20f); lineTo(4f, 6f); lineTo(10.5f, 6f)
        }
    }

    val Keyboard: ImageVector by lazy {
        strokeIcon("Keyboard", 1.9f) {
            moveTo(3f, 6f); lineTo(21f, 6f); lineTo(21f, 18f); lineTo(3f, 18f); close()
            moveTo(6.5f, 10f); lineTo(7.5f, 10f); moveTo(10.5f, 10f); lineTo(11.5f, 10f)
            moveTo(14.5f, 10f); lineTo(15.5f, 10f); moveTo(17.5f, 10f); lineTo(18f, 10f)
            moveTo(7.5f, 14.5f); lineTo(16.5f, 14.5f)
        }
    }

    val Touchpad: ImageVector by lazy {
        strokeIcon("Touchpad", 1.9f) {
            moveTo(4f, 5f); lineTo(20f, 5f); lineTo(20f, 19f); lineTo(4f, 19f); close()
            moveTo(4f, 14.5f); lineTo(20f, 14.5f); moveTo(12f, 14.5f); lineTo(12f, 19f)
        }
    }

    val Crosshair: ImageVector by lazy {
        strokeIcon("Crosshair", 1.9f) {
            moveTo(12f, 5f); arcTo(7f, 7f, 0f, true, true, 11.99f, 5f)
            moveTo(12f, 2.5f); lineTo(12f, 6.5f); moveTo(12f, 17.5f); lineTo(12f, 21.5f)
            moveTo(2.5f, 12f); lineTo(6.5f, 12f); moveTo(17.5f, 12f); lineTo(21.5f, 12f)
        }
    }

    val Expand: ImageVector by lazy {
        strokeIcon("Expand", 1.9f) {
            moveTo(15f, 4f); lineTo(20f, 4f); lineTo(20f, 9f); moveTo(20f, 4f); lineTo(14f, 10f)
            moveTo(9f, 20f); lineTo(4f, 20f); lineTo(4f, 15f); moveTo(4f, 20f); lineTo(10f, 14f)
        }
    }

    val Collapse: ImageVector by lazy {
        strokeIcon("Collapse", 1.9f) {
            moveTo(4f, 14f); lineTo(10f, 14f); lineTo(10f, 20f); moveTo(4f, 20f); lineTo(10f, 14f)
            moveTo(20f, 10f); lineTo(14f, 10f); lineTo(14f, 4f); moveTo(20f, 4f); lineTo(14f, 10f)
        }
    }

    val Tune: ImageVector by lazy {
        strokeIcon("Tune", 1.9f) {
            moveTo(4f, 6.5f); lineTo(20f, 6.5f); moveTo(8.5f, 4.5f); lineTo(8.5f, 8.5f)
            moveTo(4f, 12f); lineTo(20f, 12f); moveTo(15.5f, 10f); lineTo(15.5f, 14f)
            moveTo(4f, 17.5f); lineTo(20f, 17.5f); moveTo(10.5f, 15.5f); lineTo(10.5f, 19.5f)
        }
    }

    val Shortcuts: ImageVector by lazy {
        strokeIcon("Shortcuts", 1.9f) {
            moveTo(13f, 3f); lineTo(6f, 13f); lineTo(12f, 13f); lineTo(11f, 21f); lineTo(18f, 11f); lineTo(12f, 11f); close()
        }
    }

    val VolumeOn: ImageVector by lazy {
        strokeIcon("VolumeOn", 1.9f) {
            moveTo(4f, 9f); lineTo(8f, 9f); lineTo(13f, 5f); lineTo(13f, 19f); lineTo(8f, 15f); lineTo(4f, 15f); close()
            moveTo(16.5f, 8.8f); arcTo(4.5f, 4.5f, 0f, false, true, 16.5f, 15.2f)
            moveTo(19f, 6.3f); arcTo(8f, 8f, 0f, false, true, 19f, 17.7f)
        }
    }

    val VolumeOff: ImageVector by lazy {
        strokeIcon("VolumeOff", 1.9f) {
            moveTo(4f, 9f); lineTo(8f, 9f); lineTo(13f, 5f); lineTo(13f, 19f); lineTo(8f, 15f); lineTo(4f, 15f); close()
            moveTo(16.2f, 9.5f); lineTo(21f, 14.3f); moveTo(21f, 9.5f); lineTo(16.2f, 14.3f)
        }
    }

    val EyeOff: ImageVector by lazy {
        strokeIcon("EyeOff", 1.9f) {
            moveTo(3f, 12f); arcTo(10.5f, 9.5f, 0f, false, true, 21f, 12f)
            arcTo(10.5f, 9.5f, 0f, false, true, 3f, 12f)
            moveTo(12f, 9.5f); arcTo(2.5f, 2.5f, 0f, true, true, 11.99f, 9.5f)
            moveTo(4f, 4f); lineTo(20f, 20f)
        }
    }

    val Privacy: ImageVector get() = EyeOff

    val Clipboard: ImageVector by lazy {
        strokeIcon("Clipboard", 1.9f) {
            moveTo(9f, 3.5f); lineTo(15f, 3.5f); lineTo(15f, 6.5f); lineTo(9f, 6.5f); close()
            moveTo(9f, 5f); lineTo(6f, 5f); lineTo(6f, 20.5f); lineTo(18f, 20.5f); lineTo(18f, 5f); lineTo(15f, 5f)
            moveTo(9.5f, 11f); lineTo(14.5f, 11f); moveTo(9.5f, 15f); lineTo(14.5f, 15f)
        }
    }

    val IslandMoreSliders: ImageVector by lazy {
        strokeIcon("IslandMoreSliders", 1.9f) {
            moveTo(3.5f, 6.5f); lineTo(7f, 6.5f); circleOutline(9f, 6.5f, 2f); moveTo(11f, 6.5f); lineTo(20.5f, 6.5f)
            moveTo(3.5f, 12f); lineTo(13.5f, 12f); circleOutline(15.5f, 12f, 2f); moveTo(17.5f, 12f); lineTo(20.5f, 12f)
            moveTo(3.5f, 17.5f); lineTo(8.5f, 17.5f); circleOutline(10.5f, 17.5f, 2f); moveTo(12.5f, 17.5f); lineTo(20.5f, 17.5f)
        }
    }

    val IslandWorkspaceGrid: ImageVector by lazy {
        strokeIcon("IslandWorkspaceGrid", 1.85f) {
            roundedBox(4f, 4f, 10.5f, 10.5f, 1.6f)
            roundedBox(13.5f, 4f, 20f, 10.5f, 1.6f)
            roundedBox(4f, 13.5f, 10.5f, 20f, 1.6f)
            roundedBox(13.5f, 13.5f, 20f, 20f, 1.6f)
        }
    }

    val IslandKeyboard: ImageVector by lazy {
        strokeIcon("IslandKeyboard", 1.85f) {
            roundedBox(2.5f, 5.5f, 21.5f, 18.5f, 2.2f)
            moveTo(6.2f, 9.4f); lineTo(6.6f, 9.4f); moveTo(10f, 9.4f); lineTo(10.4f, 9.4f)
            moveTo(13.6f, 9.4f); lineTo(14f, 9.4f); moveTo(17.4f, 9.4f); lineTo(17.8f, 9.4f)
            moveTo(6.2f, 12.4f); lineTo(6.6f, 12.4f); moveTo(10f, 12.4f); lineTo(10.4f, 12.4f)
            moveTo(13.6f, 12.4f); lineTo(14f, 12.4f); moveTo(17.4f, 12.4f); lineTo(17.8f, 12.4f)
            moveTo(7.5f, 15.4f); lineTo(16.5f, 15.4f)
        }
    }

    val RightClickMouse: ImageVector by lazy {
        ImageVector.Builder(
            name = "RightClickMouse", defaultWidth = 20.dp, defaultHeight = 20.dp, viewportWidth = 24f, viewportHeight = 24f
        ).apply {
            path(fill = SolidColor(Color.Black), stroke = null) {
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
}
