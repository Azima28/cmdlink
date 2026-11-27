package com.cmdlink.app.ui

import android.Manifest
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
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
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import com.cmdlink.app.data.FileSortBy
import com.cmdlink.app.data.FsEntry
import com.cmdlink.app.data.LaunchMode
import com.cmdlink.app.data.SavedLaptop
import com.cmdlink.app.data.ShellPreset
import com.cmdlink.app.data.TransferUiState

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun FilesScreen(
    state: AppUiState,
    transferState: TransferUiState,
    bottomBarVisible: Boolean,
    onRefresh: () -> Unit,
    onOpenDir: (String) -> Unit,
    onNavigateUp: () -> Unit,
    onBackToHub: () -> Unit,
    onSearchChange: (String) -> Unit,
    onSelectSort: (FileSortBy) -> Unit,
    onToggleHidden: () -> Unit,
    onUploadUris: (List<Uri>) -> Unit,
    onDownloadEntry: (FsEntry) -> Unit,
    onOpenOnPc: (FsEntry) -> Unit,
    onCreateFolder: (String) -> Unit,
    onCreateFile: (name: String, content: String?) -> Unit,
    onRenameEntry: (FsEntry, String) -> Unit,
    onCopyEntry: (FsEntry) -> Unit,
    onCutEntry: (FsEntry) -> Unit,
    onPasteClipboard: () -> Unit,
    onClearClipboard: () -> Unit,
    onDeleteEntry: (FsEntry) -> Unit,
    onPreviewFile: (FsEntry) -> Unit,
    onClosePreview: () -> Unit,
    onOpenTerminalHere: (folderPath: String, ShellPreset, LaunchMode) -> Unit,
    onToggleTransferTray: () -> Unit,
    onCancelTransfer: (String) -> Unit,
    onRetryTransfer: (String) -> Unit,
    onDismissTransfer: (String) -> Unit,
    onClearTransfers: () -> Unit,
    onCopyBanner: (String) -> Unit,
    onSwitchLaptop: (SavedLaptop) -> Unit,
    onAddLaptop: () -> Unit,
    onToggleTheme: () -> Unit,
    onDisconnect: () -> Unit,
    onSwitchWindowsUser: (() -> Unit)? = null,
    modifier: Modifier = Modifier
) {
    val wb = LocalWorkbench.current
    val context = LocalContext.current
    val clipboard = LocalClipboardManager.current
    val fs = state.filesState

    var searchExpanded by remember { mutableStateOf(false) }
    var showFabMenu by remember { mutableStateOf(false) }
    var showMkdir by remember { mutableStateOf(false) }
    var showTouch by remember { mutableStateOf(false) }
    var renameTarget by remember { mutableStateOf<FsEntry?>(null) }
    var deleteTarget by remember { mutableStateOf<FsEntry?>(null) }
    var propsTarget by remember { mutableStateOf<FsEntry?>(null) }
    var terminalDirTarget by remember { mutableStateOf<String?>(null) }
    var pendingDownloadEntry by remember { mutableStateOf<FsEntry?>(null) }

    val uploadPicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isNotEmpty()) onUploadUris(uris)
    }

    val storagePermLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        val target = pendingDownloadEntry
        pendingDownloadEntry = null
        if (target != null) {
            if (granted) onDownloadEntry(target)
            else onCopyBanner("Storage permission required to save downloads")
        }
    }

    fun triggerDownload(entry: FsEntry) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            val granted = ContextCompat.checkSelfPermission(context, Manifest.permission.WRITE_EXTERNAL_STORAGE) == PackageManager.PERMISSION_GRANTED
            if (!granted) {
                pendingDownloadEntry = entry
                storagePermLauncher.launch(Manifest.permission.WRITE_EXTERNAL_STORAGE)
                return
            }
        }
        onDownloadEntry(entry)
    }

    val previewOpen = fs.previewLoading || fs.previewError != null || fs.activePreview != null
    BackHandler {
        when {
            showFabMenu -> showFabMenu = false
            previewOpen -> onClosePreview()
            searchExpanded || fs.searchQuery.isNotBlank() -> { searchExpanded = false; onSearchChange("") }
            fs.parentPath != null -> onNavigateUp()
            else -> onBackToHub()
        }
    }

    val navInsetsMod = if (bottomBarVisible) {
        Modifier.windowInsetsPadding(WindowInsets.navigationBars.only(WindowInsetsSides.Horizontal))
    } else {
        Modifier.navigationBarsPadding()
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .background(wb.canvas)
            .statusBarsPadding()
            .then(navInsetsMod)
    ) {
        WorkspaceTopBar(
            state = state,
            onBack = onBackToHub,
            onSwitchLaptop = onSwitchLaptop,
            onAddLaptop = onAddLaptop,
            onToggleTheme = onToggleTheme,
            onDisconnect = onDisconnect,
            onRefresh = onRefresh,
            onSwitchWindowsUser = onSwitchWindowsUser,
            extraActions = {
                IconButton(
                    onClick = {
                        if (searchExpanded && fs.searchQuery.isNotEmpty()) onSearchChange("")
                        searchExpanded = !searchExpanded
                    },
                    modifier = Modifier.size(44.dp)
                ) {
                    Icon(
                        imageVector = CmdIcons.Search,
                        contentDescription = "Search folder",
                        tint = if (searchExpanded || fs.searchQuery.isNotEmpty()) wb.accentText else wb.inkSecondary,
                        modifier = Modifier.size(19.dp)
                    )
                }
            }
        )

        ExplorerToolbar(
            filesState = fs,
            searchExpanded = searchExpanded,
            onOpenPath = onOpenDir,
            onNavigateUp = onNavigateUp,
            onSearchChange = onSearchChange,
            onSelectSort = onSelectSort,
            onToggleHidden = onToggleHidden
        )

        fs.clipboard?.let { clip ->
            Row(
                modifier = Modifier.fillMaxWidth().background(wb.surfaceAlt).padding(horizontal = 14.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                Text(
                    text = "${if (clip.isCut) "Moving" else "Copying"} ${clip.name}",
                    color = wb.inkPrimary, fontFamily = FontFamily.Monospace, fontSize = 12.sp,
                    maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f)
                )
                Button(
                    onClick = onPasteClipboard,
                    colors = ButtonDefaults.buttonColors(containerColor = wb.accent, contentColor = wb.onAccent),
                    shape = RoundedCornerShape(10.dp), contentPadding = PaddingValues(horizontal = 12.dp), modifier = Modifier.height(40.dp)
                ) { Text("Paste Here", fontSize = 12.sp, fontWeight = FontWeight.SemiBold) }
                OutlinedButton(
                    onClick = onClearClipboard, border = BorderStroke(1.dp, wb.borderInteractive),
                    shape = RoundedCornerShape(10.dp), contentPadding = PaddingValues(horizontal = 12.dp), modifier = Modifier.height(40.dp)
                ) { Text("Cancel", color = wb.inkPrimary, fontSize = 12.sp) }
            }
        }

        Box(modifier = Modifier.fillMaxWidth().weight(1f)) {
            when {
                fs.loading && fs.entries.isEmpty() -> {
                    Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(10.dp)) {
                            CircularProgressIndicator(color = wb.accent, strokeWidth = 2.5.dp, modifier = Modifier.size(28.dp))
                            Text("Loading folder...", color = wb.inkSecondary, fontSize = 13.sp)
                        }
                    }
                }
                fs.error != null && fs.entries.isEmpty() -> {
                    val fallbackDrive = remember(fs.roots) { defaultDrivePath(fs.roots) }
                    val showOpenFallback = fs.currentPath.isBlank() || !sameWinPath(fs.currentPath, fallbackDrive)
                    val drives = remember(fs.roots, showOpenFallback, fallbackDrive) {
                        val all = fs.roots?.drives.orEmpty()
                        if (showOpenFallback) all.filterNot { sameWinPath(it.path, fallbackDrive) } else all
                    }
                    val safeShortcuts = remember(fs.roots) {
                        fs.roots?.shortcuts?.filterNot { isProtectedSystemPathHint(it.path) }.orEmpty()
                    }
                    Box(
                        modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
                        contentAlignment = Alignment.Center
                    ) {
                        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
                            Text("Could not open folder", color = wb.inkPrimary, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
                            Text(fs.error, color = wb.danger, fontSize = 13.sp, textAlign = TextAlign.Center)
                            FlowRow(
                                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
                                verticalArrangement = Arrangement.spacedBy(8.dp)
                            ) {
                                if (showOpenFallback) {
                                    Button(
                                        onClick = { onOpenDir(fallbackDrive) },
                                        colors = ButtonDefaults.buttonColors(containerColor = wb.accent, contentColor = wb.onAccent),
                                        shape = RoundedCornerShape(10.dp),
                                        modifier = Modifier.heightIn(min = 44.dp)
                                    ) {
                                        Text("Open $fallbackDrive", fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, softWrap = false)
                                    }
                                }
                                if (fs.parentPath != null) {
                                    OutlinedButton(
                                        onClick = onNavigateUp,
                                        border = BorderStroke(1.dp, wb.borderInteractive),
                                        shape = RoundedCornerShape(10.dp),
                                        modifier = Modifier.heightIn(min = 44.dp)
                                    ) {
                                        Text("Go Back", color = wb.inkPrimary, fontSize = 13.sp, maxLines = 1, softWrap = false)
                                    }
                                }
                                OutlinedButton(
                                    onClick = onRefresh,
                                    border = BorderStroke(1.dp, wb.borderInteractive),
                                    shape = RoundedCornerShape(10.dp),
                                    modifier = Modifier.heightIn(min = 44.dp)
                                ) {
                                    Text("Retry", color = wb.inkPrimary, fontSize = 13.sp, maxLines = 1, softWrap = false)
                                }
                            }
                            if (drives.isNotEmpty() || safeShortcuts.isNotEmpty()) {
                                FlowRow(
                                    horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
                                    verticalArrangement = Arrangement.spacedBy(8.dp)
                                ) {
                                    drives.forEach { drive ->
                                        OutlinedButton(
                                            onClick = { onOpenDir(drive.path) },
                                            border = BorderStroke(1.dp, wb.borderInteractive),
                                            shape = RoundedCornerShape(10.dp),
                                            contentPadding = PaddingValues(horizontal = 12.dp),
                                            modifier = Modifier.heightIn(min = 44.dp)
                                        ) {
                                            Text(
                                                text = drive.name.ifBlank { drive.path },
                                                color = wb.accentText,
                                                fontFamily = FontFamily.Monospace,
                                                fontSize = 12.sp,
                                                fontWeight = FontWeight.SemiBold,
                                                maxLines = 1,
                                                softWrap = false
                                            )
                                        }
                                    }
                                    safeShortcuts.forEach { sc ->
                                        OutlinedButton(
                                            onClick = { onOpenDir(sc.path) },
                                            border = BorderStroke(1.dp, wb.borderInteractive),
                                            shape = RoundedCornerShape(10.dp),
                                            contentPadding = PaddingValues(horizontal = 12.dp),
                                            modifier = Modifier.heightIn(min = 44.dp)
                                        ) {
                                            Text(sc.name, color = wb.inkPrimary, fontSize = 12.sp, maxLines = 1, softWrap = false)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                fs.entries.isEmpty() -> {
                    Box(modifier = Modifier.fillMaxSize().padding(24.dp), contentAlignment = Alignment.Center) {
                        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text(if (fs.searchQuery.isNotBlank()) "No matching files or folders" else "Folder is empty", color = wb.inkPrimary, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
                            if (fs.searchQuery.isNotBlank()) {
                                OutlinedButton(onClick = { onSearchChange("") }, border = BorderStroke(1.dp, wb.borderInteractive), modifier = Modifier.height(44.dp)) {
                                    Text("Clear Filter", color = wb.accentText)
                                }
                            }
                        }
                    }
                }
                else -> {
                    LazyColumn(
                        modifier = Modifier.fillMaxSize().background(wb.surface),
                        contentPadding = PaddingValues(bottom = 84.dp)
                    ) {
                        if (fs.error != null) {
                            item(key = "fs_err") {
                                Box(
                                    modifier = Modifier.fillMaxWidth().padding(12.dp)
                                        .clip(RoundedCornerShape(10.dp)).background(wb.danger.copy(alpha = 0.14f)).padding(10.dp)
                                ) { Text(fs.error, color = wb.danger, fontSize = 12.sp) }
                            }
                        }
                        items(fs.entries, key = { it.path }) { entry ->
                            FileRowCard(
                                entry = entry,
                                onTap = { if (entry.isDir) onOpenDir(entry.path) else onPreviewFile(entry) },
                                onDownload = { triggerDownload(entry) },
                                onOpenOnPc = { onOpenOnPc(entry) },
                                onOpenTerminalHere = { terminalDirTarget = entry.path },
                                onCopyPath = { clipboard.setText(AnnotatedString(entry.path)); onCopyBanner("Copied path: ${entry.path}") },
                                onCopyName = { clipboard.setText(AnnotatedString(entry.name)); onCopyBanner("Copied ${entry.name}") },
                                onShowProperties = { propsTarget = entry },
                                onRename = { renameTarget = entry },
                                onCopy = { onCopyEntry(entry) },
                                onCut = { onCutEntry(entry) },
                                onDelete = { deleteTarget = entry }
                            )
                        }
                    }
                }
            }

            if (fs.currentPath.isNotBlank() && !(fs.error != null && fs.entries.isEmpty())) {
                Box(modifier = Modifier.align(Alignment.BottomEnd).padding(16.dp)) {
                    FloatingActionButton(
                        onClick = { showFabMenu = true },
                        containerColor = wb.accent,
                        contentColor = wb.onAccent,
                        shape = RoundedCornerShape(16.dp)
                    ) {
                        Icon(CmdIcons.Plus, "File actions", modifier = Modifier.size(22.dp))
                    }
                    DropdownMenu(
                        expanded = showFabMenu,
                        onDismissRequest = { showFabMenu = false },
                        containerColor = wb.surface
                    ) {
                        DropdownMenuItem(
                            leadingIcon = { Icon(CmdIcons.Upload, null, tint = wb.accentText, modifier = Modifier.size(18.dp)) },
                            text = { Text("Upload Files", color = wb.inkPrimary, fontWeight = FontWeight.SemiBold) },
                            onClick = { showFabMenu = false; uploadPicker.launch(arrayOf("*/*")) }
                        )
                        DropdownMenuItem(
                            leadingIcon = { Icon(CmdIcons.Folder, null, tint = wb.inkSecondary, modifier = Modifier.size(18.dp)) },
                            text = { Text("New Folder", color = wb.inkPrimary) },
                            onClick = { showFabMenu = false; showMkdir = true }
                        )
                        DropdownMenuItem(
                            leadingIcon = { Icon(CmdIcons.FileDoc, null, tint = wb.inkSecondary, modifier = Modifier.size(18.dp)) },
                            text = { Text("New File", color = wb.inkPrimary) },
                            onClick = { showFabMenu = false; showTouch = true }
                        )
                    }
                }
            }
        }

        FileTransferTray(transferState, onToggleTransferTray, onCancelTransfer, onRetryTransfer, onDismissTransfer, onClearTransfers)
    }

    if (previewOpen) {
        val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
        ModalBottomSheet(onDismissRequest = onClosePreview, sheetState = sheetState, containerColor = wb.surface, contentColor = wb.inkPrimary, shape = RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp), modifier = Modifier.statusBarsPadding()) {
            SyncSheetSystemBars(statusDark = wb.isDark, navDark = wb.isDark)
            FilePreviewSheetContent(
                loading = fs.previewLoading, error = fs.previewError, preview = fs.activePreview,
                onCopyPath = { p -> clipboard.setText(AnnotatedString(p)); onCopyBanner("Copied path") },
                onCopyContent = { txt -> clipboard.setText(AnnotatedString(txt)); onCopyBanner("Copied file content") },
                onClose = onClosePreview
            )
        }
    }

    if (showMkdir) CreateFolderDialog(fs.currentPath, { showMkdir = false; onCreateFolder(it) }, { showMkdir = false })
    if (showTouch) CreateFileDialog(fs.currentPath, { n, c -> showTouch = false; onCreateFile(n, c) }, { showTouch = false })
    renameTarget?.let { t -> RenameEntryDialog(t, { renameTarget = null; onRenameEntry(t, it) }, { renameTarget = null }) }
    deleteTarget?.let { t -> DeleteEntryDialog(t, { deleteTarget = null; onDeleteEntry(t) }, { deleteTarget = null }) }
    propsTarget?.let { t -> FilePropertiesDialog(t, { clipboard.setText(AnnotatedString(t.path)); onCopyBanner("Copied path") }, { clipboard.setText(AnnotatedString(t.name)); onCopyBanner("Copied ${t.name}") }, { propsTarget = null }) }
    terminalDirTarget?.let { dir -> OpenTerminalHereDialog(dir, { shell, mode -> terminalDirTarget = null; onOpenTerminalHere(dir, shell, mode) }, { terminalDirTarget = null }) }
}
