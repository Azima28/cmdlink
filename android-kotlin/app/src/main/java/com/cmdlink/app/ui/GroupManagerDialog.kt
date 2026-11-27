package com.cmdlink.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.cmdlink.app.data.DeviceGroup
import com.cmdlink.app.data.SavedLaptop

@Composable
internal fun GroupManagerDialog(
    groups: List<DeviceGroup>,
    devices: List<SavedLaptop>,
    onAddGroup: (String) -> Unit,
    onRenameGroup: (id: String, name: String) -> Unit,
    onDeleteGroup: (id: String) -> Unit,
    onDismiss: () -> Unit
) {
    val wb = LocalWorkbench.current
    var newName by remember { mutableStateOf("") }
    var editingGroup by remember { mutableStateOf<DeviceGroup?>(null) }
    var renameDraft by remember { mutableStateOf("") }
    val fc = OutlinedTextFieldDefaults.colors(
        focusedBorderColor = wb.accent, unfocusedBorderColor = wb.borderInteractive,
        focusedTextColor = wb.inkPrimary, unfocusedTextColor = wb.inkPrimary,
        focusedLabelColor = wb.accentText, unfocusedLabelColor = wb.inkSecondary, cursorColor = wb.accent
    )

    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = wb.surface,
        titleContentColor = wb.inkPrimary,
        title = { Text("Manage Device Groups", fontSize = 17.sp, fontWeight = FontWeight.SemiBold) },
        text = {
            Column(modifier = Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    OutlinedTextField(
                        value = newName, onValueChange = { newName = it },
                        placeholder = { Text("New group name") }, singleLine = true, colors = fc, modifier = Modifier.weight(1f)
                    )
                    Button(
                        onClick = { if (newName.isNotBlank()) { onAddGroup(newName); newName = "" } },
                        colors = ButtonDefaults.buttonColors(containerColor = wb.accent, contentColor = wb.onAccent),
                        shape = RoundedCornerShape(6.dp), modifier = Modifier.height(50.dp)
                    ) { Text("Add", fontWeight = FontWeight.SemiBold) }
                }
                groups.forEach { grp ->
                    val count = devices.count { it.groupId == grp.id }
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(6.dp))
                            .background(wb.surfaceAlt)
                            .border(1.dp, wb.border, RoundedCornerShape(6.dp))
                            .padding(start = 12.dp, end = 4.dp, top = 4.dp, bottom = 4.dp),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(grp.name, color = wb.inkPrimary, fontSize = 14.sp, fontWeight = FontWeight.Medium)
                            Text("$count device(s)", color = wb.inkSecondary, fontSize = 11.sp)
                        }
                        IconButton(onClick = { editingGroup = grp; renameDraft = grp.name }, modifier = Modifier.size(44.dp)) {
                            Icon(CmdIcons.Edit, "Rename ${grp.name}", tint = wb.inkSecondary, modifier = Modifier.size(16.dp))
                        }
                        if (grp.id != "default") {
                            IconButton(onClick = { onDeleteGroup(grp.id) }, modifier = Modifier.size(44.dp)) {
                                Icon(CmdIcons.Trash, "Delete ${grp.name}", tint = wb.danger, modifier = Modifier.size(16.dp))
                            }
                        }
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text("Done", color = wb.accentText, fontWeight = FontWeight.SemiBold) } }
    )

    editingGroup?.let { target ->
        AlertDialog(
            onDismissRequest = { editingGroup = null },
            containerColor = wb.surface,
            titleContentColor = wb.inkPrimary,
            title = { Text("Rename Group") },
            text = { OutlinedTextField(value = renameDraft, onValueChange = { renameDraft = it }, singleLine = true, colors = fc, modifier = Modifier.fillMaxWidth()) },
            confirmButton = {
                Button(
                    onClick = { if (renameDraft.isNotBlank()) onRenameGroup(target.id, renameDraft); editingGroup = null },
                    colors = ButtonDefaults.buttonColors(containerColor = wb.accent, contentColor = wb.onAccent)
                ) { Text("Save") }
            },
            dismissButton = { TextButton(onClick = { editingGroup = null }) { Text("Cancel", color = wb.inkSecondary) } }
        )
    }
}
