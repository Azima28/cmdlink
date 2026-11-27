package com.cmdlink.app.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.cmdlink.app.data.FsEntry
import com.cmdlink.app.data.LaunchMode
import com.cmdlink.app.data.ShellPreset

@Composable
internal fun CreateFolderDialog(currentPath: String, onCreate: (String) -> Unit, onDismiss: () -> Unit) {
    val wb = LocalWorkbench.current
    var name by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onDismiss, containerColor = wb.surface, titleContentColor = wb.inkPrimary,
        title = { Text("New Folder", fontSize = 17.sp, fontWeight = FontWeight.SemiBold) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(currentPath, color = wb.inkSecondary, fontFamily = FontFamily.Monospace, fontSize = 11.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
                OutlinedTextField(value = name, onValueChange = { name = it }, label = { Text("Folder Name") }, singleLine = true, colors = fileFieldColors(wb), modifier = Modifier.fillMaxWidth())
            }
        },
        confirmButton = {
            Button(onClick = { if (name.isNotBlank()) onCreate(name.trim()) }, enabled = name.isNotBlank(), colors = ButtonDefaults.buttonColors(containerColor = wb.accent, contentColor = wb.onAccent), shape = RoundedCornerShape(6.dp)) { Text("Create", fontWeight = FontWeight.SemiBold) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel", color = wb.inkSecondary) } }
    )
}

@Composable
internal fun CreateFileDialog(currentPath: String, onCreate: (name: String, content: String?) -> Unit, onDismiss: () -> Unit) {
    val wb = LocalWorkbench.current
    var name by remember { mutableStateOf("") }
    var content by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onDismiss, containerColor = wb.surface, titleContentColor = wb.inkPrimary,
        title = { Text("New File", fontSize = 17.sp, fontWeight = FontWeight.SemiBold) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(currentPath, color = wb.inkSecondary, fontFamily = FontFamily.Monospace, fontSize = 11.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
                OutlinedTextField(value = name, onValueChange = { name = it }, label = { Text("File Name (e.g. notes.txt)") }, singleLine = true, colors = fileFieldColors(wb), modifier = Modifier.fillMaxWidth())
                OutlinedTextField(value = content, onValueChange = { content = it }, label = { Text("Initial Content (optional)") }, minLines = 2, maxLines = 5, colors = fileFieldColors(wb), modifier = Modifier.fillMaxWidth())
            }
        },
        confirmButton = {
            Button(onClick = { if (name.isNotBlank()) onCreate(name.trim(), content.ifEmpty { null }) }, enabled = name.isNotBlank(), colors = ButtonDefaults.buttonColors(containerColor = wb.accent, contentColor = wb.onAccent), shape = RoundedCornerShape(6.dp)) { Text("Create", fontWeight = FontWeight.SemiBold) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel", color = wb.inkSecondary) } }
    )
}

@Composable
internal fun RenameEntryDialog(entry: FsEntry, onRename: (String) -> Unit, onDismiss: () -> Unit) {
    val wb = LocalWorkbench.current
    var newName by remember(entry.path) { mutableStateOf(entry.name) }
    AlertDialog(
        onDismissRequest = onDismiss, containerColor = wb.surface, titleContentColor = wb.inkPrimary,
        title = { Text("Rename", fontSize = 17.sp, fontWeight = FontWeight.SemiBold) },
        text = { OutlinedTextField(value = newName, onValueChange = { newName = it }, label = { Text("New Name") }, singleLine = true, colors = fileFieldColors(wb), modifier = Modifier.fillMaxWidth()) },
        confirmButton = {
            Button(onClick = { if (newName.isNotBlank()) onRename(newName.trim()) }, enabled = newName.isNotBlank() && newName.trim() != entry.name, colors = ButtonDefaults.buttonColors(containerColor = wb.accent, contentColor = wb.onAccent), shape = RoundedCornerShape(6.dp)) { Text("Rename", fontWeight = FontWeight.SemiBold) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel", color = wb.inkSecondary) } }
    )
}

@Composable
internal fun DeleteEntryDialog(entry: FsEntry, onConfirm: () -> Unit, onDismiss: () -> Unit) {
    val wb = LocalWorkbench.current
    AlertDialog(
        onDismissRequest = onDismiss, containerColor = wb.surface, titleContentColor = wb.inkPrimary, textContentColor = wb.inkSecondary,
        title = { Text(if (entry.isProtected) "Protected System Item" else if (entry.isDir) "Delete Folder?" else "Delete File?", fontSize = 17.sp, fontWeight = FontWeight.SemiBold) },
        text = {
            Text(
                when {
                    entry.isProtected -> "\"${entry.name}\" is a protected OS folder or junction. CmdLink blocks deletion to keep Windows safe."
                    entry.isDir -> "Permanently delete folder \"${entry.name}\" and all files inside it on the laptop?"
                    else -> "Permanently delete \"${entry.name}\" on the laptop?"
                },
                fontSize = 13.sp, lineHeight = 19.sp
            )
        },
        confirmButton = {
            if (!entry.isProtected) {
                Button(onClick = onConfirm, colors = ButtonDefaults.buttonColors(containerColor = if (wb.isDark) Color(0xFFDC2626) else wb.danger, contentColor = Color.White), shape = RoundedCornerShape(6.dp)) { Text("Delete", fontWeight = FontWeight.SemiBold) }
            } else TextButton(onClick = onDismiss) { Text("OK", color = wb.accentText, fontWeight = FontWeight.SemiBold) }
        },
        dismissButton = { if (!entry.isProtected) OutlinedButton(onClick = onDismiss, border = BorderStroke(1.dp, wb.borderInteractive)) { Text("Cancel", color = wb.inkPrimary) } }
    )
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun OpenTerminalHereDialog(folderPath: String, onLaunch: (ShellPreset, LaunchMode) -> Unit, onDismiss: () -> Unit) {
    val wb = LocalWorkbench.current
    var mode by remember { mutableStateOf(LaunchMode.PTY) }
    AlertDialog(
        onDismissRequest = onDismiss, containerColor = wb.surface, titleContentColor = wb.inkPrimary,
        title = { Text("Open Terminal Here", fontSize = 17.sp, fontWeight = FontWeight.SemiBold) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(folderPath, color = wb.inkSecondary, fontFamily = FontFamily.Monospace, fontSize = 11.sp, maxLines = 3, overflow = TextOverflow.Ellipsis)
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    LaunchMode.entries.forEach { m ->
                        val active = mode == m
                        Box(
                            modifier = Modifier.weight(1f).heightIn(min = 44.dp).clip(RoundedCornerShape(6.dp))
                                .background(if (active) wb.surfaceAlt else wb.canvas)
                                .border(1.dp, if (active) wb.accent else wb.borderInteractive, RoundedCornerShape(6.dp))
                                .clickable { mode = m }.padding(horizontal = 8.dp, vertical = 8.dp),
                            contentAlignment = Alignment.Center
                        ) { Text(if (m == LaunchMode.PTY) "Background PTY" else "Visible Window", color = if (active) wb.accentText else wb.inkPrimary, fontSize = 12.sp, fontWeight = FontWeight.Medium) }
                    }
                }
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf(ShellPreset.CMD, ShellPreset.POWERSHELL, ShellPreset.GITBASH, ShellPreset.WSL, ShellPreset.PWSH).forEach { shell ->
                        Button(onClick = { onLaunch(shell, mode) }, shape = RoundedCornerShape(6.dp), colors = ButtonDefaults.buttonColors(containerColor = wb.accent, contentColor = wb.onAccent), modifier = Modifier.heightIn(min = 44.dp)) {
                            Text(shell.label, fontWeight = FontWeight.SemiBold, fontSize = 13.sp)
                        }
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text("Cancel", color = wb.inkSecondary) } }
    )
}

@Composable
internal fun FilePropertiesDialog(entry: FsEntry, onCopyPath: () -> Unit, onCopyName: () -> Unit, onDismiss: () -> Unit) {
    val wb = LocalWorkbench.current
    val attrs = listOfNotNull(if (entry.readonly) "Read-only" else null, if (entry.hidden) "Hidden" else null, if (entry.isProtected) "Protected" else null).ifEmpty { listOf("Standard") }.joinToString(", ")
    AlertDialog(
        onDismissRequest = onDismiss, containerColor = wb.surface, titleContentColor = wb.inkPrimary,
        title = { Text(entry.name, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, maxLines = 2, overflow = TextOverflow.Ellipsis) },
        text = {
            Column(modifier = Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text("Path: ${entry.path}", color = wb.inkPrimary, fontFamily = FontFamily.Monospace, fontSize = 12.sp)
                Text("Type: ${if (entry.isDir) "Folder" else entry.category.ifBlank { "file" }}", color = wb.inkSecondary, fontSize = 12.sp)
                if (!entry.isDir) Text("Size: ${formatFileSize(entry.size)} (${entry.size} bytes)", color = wb.inkSecondary, fontSize = 12.sp)
                if (entry.modifiedMs > 0L) Text("Modified: ${formatModifiedTime(entry.modifiedMs)}", color = wb.inkSecondary, fontSize = 12.sp)
                Text("Attributes: $attrs", color = wb.inkSecondary, fontSize = 12.sp)
            }
        },
        confirmButton = {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                TextButton(onClick = { onCopyName(); onDismiss() }) { Text("Copy Name", color = wb.inkPrimary) }
                TextButton(onClick = { onCopyPath(); onDismiss() }) { Text("Copy Path", color = wb.accentText, fontWeight = FontWeight.SemiBold) }
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Close", color = wb.inkSecondary) } }
    )
}

@Composable
private fun fileFieldColors(wb: WorkbenchColors) = OutlinedTextFieldDefaults.colors(
    focusedBorderColor = wb.accent, unfocusedBorderColor = wb.borderInteractive,
    focusedTextColor = wb.inkPrimary, unfocusedTextColor = wb.inkPrimary,
    focusedLabelColor = wb.accentText, unfocusedLabelColor = wb.inkSecondary, cursorColor = wb.accent
)
