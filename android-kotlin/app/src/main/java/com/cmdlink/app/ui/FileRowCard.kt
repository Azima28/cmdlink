package com.cmdlink.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.cmdlink.app.data.FsEntry

@Composable
internal fun FileRowCard(
    entry: FsEntry,
    onTap: () -> Unit,
    onDownload: () -> Unit,
    onOpenOnPc: () -> Unit,
    onOpenTerminalHere: () -> Unit,
    onCopyPath: () -> Unit,
    onCopyName: () -> Unit,
    onShowProperties: () -> Unit,
    onRename: () -> Unit,
    onCopy: () -> Unit,
    onCut: () -> Unit,
    onDelete: () -> Unit
) {
    val wb = LocalWorkbench.current
    var showMenu by remember { mutableStateOf(false) }
    val (icon, iconTint, badgeBg) = remember(entry, wb.isDark) { classifyEntryVisual(entry, wb) }
    val metaLine = remember(entry) {
        buildList {
            add(if (entry.isDir) "Folder" else formatFileSize(entry.size))
            val t = formatModifiedTime(entry.modifiedMs)
            if (t.isNotEmpty()) add(t)
            if (!entry.isDir && entry.extension.isNotBlank()) add(entry.extension.uppercase().take(6))
            if (entry.readonly && !entry.isDir) add("RO")
            if (entry.hidden) add("Hidden")
        }.joinToString(" - ")
    }

    Column(modifier = Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = 62.dp)
                .clickable(onClick = onTap)
                .padding(start = 16.dp, top = 8.dp, bottom = 8.dp, end = 4.dp),
            verticalAlignment = Alignment.CenterVertically
        ) {
            Box(
                modifier = Modifier
                    .size(38.dp)
                    .clip(RoundedCornerShape(10.dp))
                    .background(badgeBg),
                contentAlignment = Alignment.Center
            ) {
                Icon(icon, null, tint = iconTint, modifier = Modifier.size(19.dp))
            }

            Spacer(Modifier.width(12.dp))

            Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(
                        text = entry.name,
                        color = wb.inkPrimary,
                        fontSize = 14.sp,
                        fontWeight = if (entry.isDir) FontWeight.SemiBold else FontWeight.Medium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false)
                    )
                    if (entry.isProtected) {
                        Icon(CmdIcons.Shield, "Protected system item", tint = wb.inkSecondary, modifier = Modifier.size(13.dp))
                    }
                }
                Text(
                    text = metaLine,
                    color = wb.inkSecondary,
                    fontSize = 12.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis
                )
            }

            Box {
                IconButton(onClick = { showMenu = true }, modifier = Modifier.size(48.dp)) {
                    Icon(CmdIcons.More, "Actions for ${entry.name}", tint = wb.inkSecondary, modifier = Modifier.size(18.dp))
                }
                DropdownMenu(expanded = showMenu, onDismissRequest = { showMenu = false }, containerColor = wb.surface) {
                    if (entry.isDir) {
                        DropdownMenuItem(text = { Text("Open Terminal Here", color = wb.accentText, fontWeight = FontWeight.SemiBold) }, onClick = { showMenu = false; onOpenTerminalHere() })
                    } else {
                        DropdownMenuItem(text = { Text("Download to Phone", color = wb.accentText, fontWeight = FontWeight.SemiBold) }, onClick = { showMenu = false; onDownload() })
                        DropdownMenuItem(text = { Text("Open on PC", color = wb.inkPrimary) }, onClick = { showMenu = false; onOpenOnPc() })
                    }
                    DropdownMenuItem(text = { Text(if (entry.isDir) "Open Folder" else "Preview", color = wb.inkPrimary) }, onClick = { showMenu = false; onTap() })
                    DropdownMenuItem(text = { Text("Properties", color = wb.inkPrimary) }, onClick = { showMenu = false; onShowProperties() })
                    DropdownMenuItem(text = { Text("Copy Path", color = wb.inkPrimary) }, onClick = { showMenu = false; onCopyPath() })
                    DropdownMenuItem(text = { Text("Copy Name", color = wb.inkPrimary) }, onClick = { showMenu = false; onCopyName() })
                    HorizontalDivider(color = wb.border)
                    if (!entry.isProtected) {
                        DropdownMenuItem(text = { Text("Rename", color = wb.inkPrimary) }, onClick = { showMenu = false; onRename() })
                    }
                    DropdownMenuItem(text = { Text("Copy", color = wb.inkPrimary) }, onClick = { showMenu = false; onCopy() })
                    if (!entry.isProtected) {
                        DropdownMenuItem(text = { Text("Cut", color = wb.inkPrimary) }, onClick = { showMenu = false; onCut() })
                    }
                    DropdownMenuItem(
                        text = { Text(if (entry.isProtected) "Protected (Cannot Delete)" else "Delete", color = if (entry.isProtected) wb.inkSecondary else wb.danger) },
                        onClick = { showMenu = false; onDelete() }
                    )
                }
            }
        }
        HorizontalDivider(
            thickness = 0.5.dp,
            color = wb.border.copy(alpha = 0.55f),
            modifier = Modifier.padding(start = 66.dp)
        )
    }
}

private fun classifyEntryVisual(entry: FsEntry, wb: WorkbenchColors): Triple<ImageVector, Color, Color> {
    if (entry.isDir) return Triple(CmdIcons.Folder, wb.accentText, wb.accentMuted)
    return when (entry.category.lowercase()) {
        "code" -> Triple(CmdIcons.FileCode, wb.info, wb.surfaceAlt)
        "executable" -> Triple(CmdIcons.FileGeneric, wb.liveText, wb.surfaceAlt)
        "archive" -> Triple(CmdIcons.FileArchive, wb.inkPrimary, wb.surfaceAlt)
        "text", "document" -> Triple(CmdIcons.FileDoc, wb.inkPrimary, wb.surfaceAlt)
        else -> Triple(CmdIcons.FileGeneric, wb.inkSecondary, wb.surfaceAlt)
    }
}
