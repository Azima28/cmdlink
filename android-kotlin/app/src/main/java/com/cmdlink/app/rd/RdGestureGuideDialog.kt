package com.cmdlink.app.rd

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.cmdlink.app.ui.CmdIcons
import com.cmdlink.app.ui.LocalWorkbench

private data class GestureRowItem(val step: String, val title: String, val summary: String)

private val GESTURE_ROWS = listOf(
    GestureRowItem("1", "Tap", "Left-click at cursor (Trackpad) or under finger (Touch)."),
    GestureRowItem("2", "Tap & Hold / 2-Finger Tap", "Hold 0.4s or tap with two fingers to right-click."),
    GestureRowItem("3", "Drag", "Slide one finger to move cursor, or pan while zoomed."),
    GestureRowItem("4", "Double-Tap & Drag", "Tap twice and hold on the second tap to drag windows."),
    GestureRowItem("5", "2-Finger Scroll", "Slide two fingers up or down to scroll pages."),
    GestureRowItem("6", "Pinch Zoom", "Pinch to zoom 1x to 8x; screen follows cursor at edges.")
)

@Composable
fun RdGestureGuideDialog(onDismiss: () -> Unit) {
    val wb = LocalWorkbench.current
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Column(
            modifier = Modifier.padding(horizontal = 20.dp, vertical = 16.dp).widthIn(max = 420.dp).fillMaxWidth()
                .clip(RoundedCornerShape(18.dp)).background(wb.surface)
                .border(1.dp, wb.borderInteractive, RoundedCornerShape(18.dp)).padding(18.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Box(
                    modifier = Modifier.size(38.dp).clip(RoundedCornerShape(10.dp)).background(wb.accentMuted),
                    contentAlignment = Alignment.Center
                ) { Icon(CmdIcons.GestureTap, null, tint = wb.accentText, modifier = Modifier.size(20.dp)) }
                Column(modifier = Modifier.weight(1f)) {
                    Text("Touch & Gesture Guide", color = wb.inkPrimary, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
                    Text("Six quick gestures for full desktop control", color = wb.inkSecondary, fontSize = 12.sp)
                }
            }
            HorizontalDivider(thickness = 1.dp, color = wb.border)
            Column(modifier = Modifier.fillMaxWidth().verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                GESTURE_ROWS.forEach { row ->
                    Row(modifier = Modifier.fillMaxWidth(), verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        Box(
                            modifier = Modifier.size(28.dp).clip(RoundedCornerShape(8.dp)).background(wb.surfaceAlt)
                                .border(1.dp, wb.border, RoundedCornerShape(8.dp)),
                            contentAlignment = Alignment.Center
                        ) { Text(row.step, color = wb.inkPrimary, fontSize = 12.sp, fontWeight = FontWeight.SemiBold) }
                        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            Text(row.title, color = wb.inkPrimary, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                            Text(row.summary, color = wb.inkSecondary, fontSize = 12.sp, lineHeight = 16.sp)
                        }
                    }
                }
            }
            Button(
                onClick = onDismiss,
                colors = ButtonDefaults.buttonColors(containerColor = wb.accent, contentColor = wb.onAccent),
                shape = RoundedCornerShape(10.dp),
                modifier = Modifier.fillMaxWidth().height(48.dp)
            ) { Text("Continue", fontSize = 14.sp, fontWeight = FontWeight.SemiBold) }
        }
    }
}
