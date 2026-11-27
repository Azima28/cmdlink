package com.cmdlink.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.cmdlink.app.data.SessionInfo

@Composable
fun SessionCard(
    session: SessionInfo,
    isActive: Boolean,
    onOpen: () -> Unit,
    onFocus: () -> Unit,
    onCtrlC: () -> Unit,
    onDetach: (() -> Unit)?,
    onRequestKill: () -> Unit
) {
    val wb = LocalWorkbench.current
    var showMenu by remember { mutableStateOf(false) }

    val metaLine = buildList {
        add("${session.shell} - PID ${session.pid}")
        if (session.isSelf) add("Host")
        if (!session.alive) add("Exited")
        else if (session.preview.isNotBlank()) add(session.preview.trim())
    }.joinToString(" | ")

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .height(IntrinsicSize.Min)
            .heightIn(min = 64.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(if (isActive) wb.accentMuted else wb.surface)
            .clickable(onClick = onOpen),
        verticalAlignment = Alignment.CenterVertically
    ) {
        if (isActive || session.attached) {
            Box(
                modifier = Modifier
                    .width(3.dp)
                    .fillMaxHeight()
                    .background(if (isActive) wb.accent else wb.live)
            )
        }

        Spacer(Modifier.width(if (isActive || session.attached) 11.dp else 14.dp))

        Box(
            modifier = Modifier
                .size(38.dp)
                .clip(RoundedCornerShape(10.dp))
                .background(if (session.attached) wb.live.copy(alpha = 0.14f) else wb.surfaceAlt),
            contentAlignment = Alignment.Center
        ) {
            Icon(
                imageVector = if (session.isExternal) CmdIcons.WindowFocus else CmdIcons.Terminal,
                contentDescription = null,
                tint = if (session.attached) wb.liveText else wb.accentText,
                modifier = Modifier.size(18.dp)
            )
        }

        Spacer(Modifier.width(12.dp))

        Column(
            modifier = Modifier.weight(1f).padding(vertical = 10.dp),
            verticalArrangement = Arrangement.spacedBy(3.dp)
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp)
            ) {
                Text(
                    text = session.title.ifBlank { "${session.shell}.exe" },
                    color = wb.inkPrimary,
                    fontSize = 14.sp,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false)
                )
                Box(
                    modifier = Modifier
                        .clip(RoundedCornerShape(6.dp))
                        .background(if (session.attached) wb.live.copy(alpha = 0.14f) else wb.surfaceAlt)
                        .padding(horizontal = 6.dp, vertical = 1.dp)
                ) {
                    Text(
                        text = session.hostBadge,
                        color = if (session.attached) wb.liveText else wb.inkSecondary,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 10.sp,
                        fontWeight = FontWeight.SemiBold
                    )
                }
            }

            Text(
                text = metaLine,
                color = if (!session.alive) wb.danger else wb.inkSecondary,
                fontSize = 12.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis
            )
        }

        Box {
            IconButton(onClick = { showMenu = true }, modifier = Modifier.size(48.dp)) {
                Icon(CmdIcons.More, "Session actions", tint = wb.inkSecondary, modifier = Modifier.size(18.dp))
            }
            DropdownMenu(
                expanded = showMenu,
                onDismissRequest = { showMenu = false },
                containerColor = wb.surface
            ) {
                DropdownMenuItem(
                    text = { Text(if (session.attached) "Open Console" else "Attach", color = wb.accentText, fontWeight = FontWeight.SemiBold) },
                    onClick = { showMenu = false; onOpen() }
                )
                if (session.isExternal) {
                    DropdownMenuItem(
                        text = { Text("Focus PC Window", color = wb.inkPrimary) },
                        onClick = { showMenu = false; onFocus() }
                    )
                }
                DropdownMenuItem(
                    text = { Text("Send Ctrl+C", color = wb.inkPrimary) },
                    onClick = { showMenu = false; onCtrlC() }
                )
                if (onDetach != null) {
                    DropdownMenuItem(
                        text = { Text("Detach (Keep on PC)", color = wb.inkPrimary) },
                        onClick = { showMenu = false; onDetach() }
                    )
                }
                if (!session.isSelf) {
                    HorizontalDivider(color = wb.border)
                    DropdownMenuItem(
                        text = { Text("Terminate Process", color = wb.danger) },
                        onClick = { showMenu = false; onRequestKill() }
                    )
                }
            }
        }
    }
}
