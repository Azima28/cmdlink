package com.cmdlink.app.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.cmdlink.app.data.FsListing
import com.cmdlink.app.data.FsRoots
import com.cmdlink.app.data.LaunchMode
import com.cmdlink.app.data.ShellPreset

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NewShellSheetContent(
    creating: Boolean,
    onLoadRoots: suspend () -> Result<FsRoots>,
    onListDir: suspend (String) -> Result<FsListing>,
    onCreateFolder: suspend (parent: String, name: String) -> Result<Unit>,
    onCopyBanner: (String) -> Unit,
    onLaunch: (ShellPreset, LaunchMode, String) -> Unit,
    onCancel: () -> Unit
) {
    val wb = LocalWorkbench.current
    var selectedShell by remember { mutableStateOf(ShellPreset.CMD) }
    var selectedMode by remember { mutableStateOf(LaunchMode.PTY) }
    var cwd by remember { mutableStateOf("") }
    var showFolderPicker by remember { mutableStateOf(false) }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .navigationBarsPadding()
            .padding(horizontal = 20.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp)
    ) {
        Text("Open New Shell", color = wb.inkPrimary, fontSize = 18.sp, fontWeight = FontWeight.SemiBold)

        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text("Shell", color = wb.inkSecondary, fontSize = 12.sp, fontWeight = FontWeight.Medium)
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                listOf(ShellPreset.CMD, ShellPreset.POWERSHELL, ShellPreset.GITBASH).forEach { preset ->
                    ShellPresetChip(preset, selectedShell == preset, Modifier.weight(1f)) { selectedShell = preset }
                }
            }
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                listOf(ShellPreset.PWSH, ShellPreset.WSL).forEach { preset ->
                    ShellPresetChip(preset, selectedShell == preset, Modifier.weight(1f)) { selectedShell = preset }
                }
            }
        }

        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text("Launch Mode", color = wb.inkSecondary, fontSize = 12.sp, fontWeight = FontWeight.Medium)
            LaunchMode.entries.forEach { mode ->
                val active = selectedMode == mode
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(6.dp))
                        .background(if (active) wb.surfaceAlt else wb.canvas)
                        .border(1.dp, if (active) wb.accent else wb.borderInteractive, RoundedCornerShape(6.dp))
                        .clickable { selectedMode = mode }
                        .padding(horizontal = 12.dp, vertical = 10.dp)
                ) {
                    Text(mode.label, color = if (active) wb.accentText else wb.inkPrimary, fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
                    Text(mode.detail, color = wb.inkSecondary, fontSize = 12.sp)
                }
            }
        }

        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedTextField(
                value = cwd,
                onValueChange = { cwd = it },
                label = { Text("Working Directory (optional)") },
                placeholder = { Text("Default user folder", fontFamily = FontFamily.Monospace) },
                trailingIcon = if (cwd.isNotEmpty()) {
                    {
                        IconButton(onClick = { cwd = "" }, modifier = Modifier.size(44.dp)) {
                            Icon(CmdIcons.Close, "Clear folder", tint = wb.inkSecondary, modifier = Modifier.size(16.dp))
                        }
                    }
                } else null,
                singleLine = true,
                shape = RoundedCornerShape(6.dp),
                colors = OutlinedTextFieldDefaults.colors(
                    focusedBorderColor = wb.accent, unfocusedBorderColor = wb.borderInteractive,
                    focusedTextColor = wb.inkPrimary, unfocusedTextColor = wb.inkPrimary,
                    focusedLabelColor = wb.accentText, unfocusedLabelColor = wb.inkSecondary, cursorColor = wb.accent
                ),
                textStyle = TextStyle(fontFamily = FontFamily.Monospace, fontSize = 13.sp),
                modifier = Modifier.fillMaxWidth()
            )

            OutlinedButton(
                onClick = { showFolderPicker = true },
                shape = RoundedCornerShape(10.dp),
                border = BorderStroke(1.dp, wb.borderInteractive),
                modifier = Modifier.fillMaxWidth().height(48.dp)
            ) {
                Icon(CmdIcons.Folder, null, tint = wb.accentText, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(8.dp))
                Text("Browse Folder", color = wb.accentText, fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
            }
        }

        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            OutlinedButton(
                onClick = onCancel,
                shape = RoundedCornerShape(6.dp),
                border = BorderStroke(1.dp, wb.borderInteractive),
                modifier = Modifier.weight(1f).height(48.dp)
            ) { Text("Cancel", color = wb.inkPrimary) }
            Button(
                onClick = { onLaunch(selectedShell, selectedMode, cwd.trim().removeSurrounding("\"").trim()) },
                enabled = !creating,
                shape = RoundedCornerShape(6.dp),
                colors = ButtonDefaults.buttonColors(containerColor = wb.accent, contentColor = wb.onAccent),
                modifier = Modifier.weight(2f).height(48.dp)
            ) { Text("Launch ${selectedShell.label}", fontWeight = FontWeight.SemiBold) }
        }
        Spacer(Modifier.height(8.dp))
    }

    if (showFolderPicker) {
        val pickerSheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
        ModalBottomSheet(
            onDismissRequest = { showFolderPicker = false },
            sheetState = pickerSheetState,
            containerColor = wb.surface,
            contentColor = wb.inkPrimary,
            shape = RoundedCornerShape(topStart = 12.dp, topEnd = 12.dp),
            modifier = Modifier.statusBarsPadding()
        ) {
            SyncSheetSystemBars(statusDark = wb.isDark, navDark = wb.isDark)
            FolderPickerSheetContent(
                initialPath = cwd.trim().removeSurrounding("\"").trim(),
                onLoadRoots = onLoadRoots,
                onListDir = onListDir,
                onCreateFolder = onCreateFolder,
                onCopyBanner = onCopyBanner,
                onUseFolder = { picked ->
                    cwd = picked
                    showFolderPicker = false
                },
                onCancel = { showFolderPicker = false }
            )
        }
    }
}

@Composable
private fun ShellPresetChip(
    preset: ShellPreset,
    active: Boolean,
    modifier: Modifier,
    onClick: () -> Unit
) {
    val wb = LocalWorkbench.current
    Box(
        modifier = modifier
            .height(46.dp)
            .clip(RoundedCornerShape(6.dp))
            .background(if (active) wb.surfaceAlt else wb.canvas)
            .border(1.dp, if (active) wb.accent else wb.borderInteractive, RoundedCornerShape(6.dp))
            .clickable(onClick = onClick),
        contentAlignment = Alignment.Center
    ) {
        Text(
            text = preset.label,
            color = if (active) wb.accentText else wb.inkPrimary,
            fontSize = 13.sp,
            fontWeight = FontWeight.SemiBold
        )
    }
}
