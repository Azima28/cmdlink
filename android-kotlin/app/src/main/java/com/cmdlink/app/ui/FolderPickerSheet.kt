package com.cmdlink.app.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.cmdlink.app.data.FsListing
import com.cmdlink.app.data.FsRoots
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

@Composable
internal fun FolderPickerSheetContent(
    initialPath: String,
    onLoadRoots: suspend () -> Result<FsRoots>,
    onListDir: suspend (String) -> Result<FsListing>,
    onCreateFolder: suspend (parent: String, name: String) -> Result<Unit>,
    onCopyBanner: (String) -> Unit,
    onUseFolder: (String) -> Unit,
    onCancel: () -> Unit
) {
    val wb = LocalWorkbench.current
    val scope = rememberCoroutineScope()
    val clipboard = LocalClipboardManager.current

    var roots by remember { mutableStateOf<FsRoots?>(null) }
    var listing by remember { mutableStateOf<FsListing?>(null) }
    var currentPath by remember { mutableStateOf(initialPath.trim()) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var showNewFolder by remember { mutableStateOf(false) }

    fun navigateTo(path: String, allowFallback: Boolean = false) {
        scope.launch {
            loading = true; error = null
            val primary = onListDir(path)
            val primaryListing = primary.getOrNull()
            if (primaryListing != null) {
                listing = primaryListing; currentPath = primaryListing.path; loading = false
                return@launch
            }
            val err = primary.exceptionOrNull() ?: IllegalStateException("Cannot open folder")
            if (err is CancellationException) throw err
            if (allowFallback && isRecoverablePathError(err)) {
                val candidates = buildList {
                    val defDrive = defaultDrivePath(roots)
                    if (!sameWinPath(path, defDrive)) add(defDrive)
                    if (!sameWinPath(path, "C:\\") && !sameWinPath(defDrive, "C:\\")) add("C:\\")
                    roots?.drives?.forEach { d ->
                        if (d.path.isNotBlank() && !sameWinPath(path, d.path) && none { sameWinPath(it, d.path) }) add(d.path)
                    }
                }
                var lastErr: Throwable = err
                for (candidate in candidates) {
                    val retry = onListDir(candidate)
                    val ok = retry.getOrNull()
                    if (ok != null) {
                        listing = ok; currentPath = ok.path; loading = false
                        return@launch
                    }
                    val retryErr = retry.exceptionOrNull()
                    if (retryErr is CancellationException) throw retryErr
                    if (retryErr != null) {
                        lastErr = retryErr
                        if (!isRecoverablePathError(retryErr)) break
                    }
                }
                error = lastErr.message ?: "Cannot open folder"; loading = false
            } else {
                error = err.message ?: "Cannot open folder"; loading = false
            }
        }
    }

    val canGoBack = listing?.parent != null
    BackHandler(enabled = canGoBack) {
        listing?.parent?.let { navigateTo(it) }
    }

    LaunchedEffect(Unit) {
        loading = true
        val r = onLoadRoots().getOrNull()
        roots = r
        val start = initialPath.trim().ifBlank { defaultInitialPath(r) }
        navigateTo(start, allowFallback = true)
    }

    val crumbs = remember(currentPath) { parseWindowsBreadcrumbs(currentPath) }
    val crumbListState = rememberLazyListState()
    LaunchedEffect(crumbs.size) { if (crumbs.isNotEmpty()) crumbListState.animateScrollToItem(crumbs.lastIndex) }

    Column(
        modifier = Modifier.fillMaxWidth().navigationBarsPadding().padding(horizontal = 16.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp)
    ) {
        Text("Pick Working Directory", color = wb.inkPrimary, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)

        roots?.let { r ->
            val safeShortcuts = remember(r) { r.shortcuts.filterNot { isProtectedSystemPathHint(it.path) } }
            LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                items(r.drives, key = { "pk_d_${it.path}" }) { d -> PickerChip(d.name, currentPath.startsWith(d.path, ignoreCase = true)) { navigateTo(d.path) } }
                items(safeShortcuts, key = { "pk_s_${it.path}" }) { s -> PickerChip(s.name, currentPath.equals(s.path, ignoreCase = true)) { navigateTo(s.path) } }
            }
        }

        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            Box(
                modifier = Modifier
                    .size(44.dp)
                    .clip(RoundedCornerShape(6.dp))
                    .background(if (canGoBack) wb.surfaceAlt else wb.canvas)
                    .border(1.dp, if (canGoBack) wb.borderInteractive else wb.border, RoundedCornerShape(6.dp))
                    .clickable(enabled = canGoBack) { listing?.parent?.let { navigateTo(it) } },
                contentAlignment = Alignment.Center
            ) {
                Icon(
                    imageVector = CmdIcons.Back,
                    contentDescription = "Back to parent folder",
                    tint = if (canGoBack) wb.inkPrimary else wb.inkSecondary.copy(alpha = 0.4f),
                    modifier = Modifier.size(20.dp)
                )
            }

            if (crumbs.isNotEmpty()) {
                LazyRow(
                    state = crumbListState,
                    modifier = Modifier.weight(1f).height(44.dp).clip(RoundedCornerShape(6.dp)).background(wb.terminalBg).border(1.dp, wb.border, RoundedCornerShape(6.dp)).padding(horizontal = 6.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    itemsIndexed(crumbs, key = { i, c -> "${i}_${c.second}" }) { idx, (label, path) ->
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Box(modifier = Modifier.height(44.dp).clickable { navigateTo(path) }.padding(horizontal = 6.dp), contentAlignment = Alignment.Center) {
                                Text(label, color = if (idx == crumbs.lastIndex) wb.accentText else wb.inkPrimary, fontFamily = FontFamily.Monospace, fontSize = 12.sp, fontWeight = if (idx == crumbs.lastIndex) FontWeight.SemiBold else FontWeight.Normal)
                            }
                            if (idx < crumbs.lastIndex) Text(">", color = wb.inkSecondary, fontSize = 12.sp)
                        }
                    }
                }
            } else {
                Box(
                    modifier = Modifier.weight(1f).height(44.dp).clip(RoundedCornerShape(6.dp)).background(wb.terminalBg).border(1.dp, wb.border, RoundedCornerShape(6.dp)).padding(horizontal = 10.dp),
                    contentAlignment = Alignment.CenterStart
                ) {
                    Text(currentPath.ifBlank { "Loading..." }, color = wb.inkSecondary, fontFamily = FontFamily.Monospace, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }

        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            PickerChip("+ New Folder", active = false, enabled = currentPath.isNotBlank()) { showNewFolder = true }
            PickerChip("Copy Path", active = false, enabled = currentPath.isNotBlank()) { clipboard.setText(AnnotatedString(currentPath)); onCopyBanner("Copied $currentPath") }
        }

        Box(
            modifier = Modifier.fillMaxWidth().heightIn(min = 200.dp, max = 330.dp)
                .clip(RoundedCornerShape(8.dp)).background(wb.terminalBg).border(1.dp, wb.border, RoundedCornerShape(8.dp))
        ) {
            when {
                loading -> CircularProgressIndicator(color = wb.accent, modifier = Modifier.align(Alignment.Center).size(24.dp), strokeWidth = 2.dp)
                error != null -> Text(error!!, color = wb.danger, fontSize = 13.sp, modifier = Modifier.align(Alignment.Center).padding(16.dp))
                listing?.entries.isNullOrEmpty() -> Text("Empty folder", color = wb.inkSecondary, fontSize = 13.sp, modifier = Modifier.align(Alignment.Center))
                else -> LazyColumn(contentPadding = PaddingValues(8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    items(listing!!.entries, key = { it.path }) { entry ->
                        Row(
                            modifier = Modifier.fillMaxWidth().heightIn(min = 44.dp).clip(RoundedCornerShape(6.dp))
                                .background(if (entry.isDir) wb.surface else wb.terminalBg)
                                .clickable(enabled = entry.isDir) { navigateTo(entry.path) }
                                .padding(horizontal = 10.dp, vertical = 8.dp),
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            Icon(if (entry.isDir) CmdIcons.Folder else CmdIcons.FileGeneric, null, tint = if (entry.isDir) wb.accentText else wb.inkSecondary, modifier = Modifier.size(18.dp))
                            Spacer(Modifier.width(8.dp))
                            Text(entry.name, color = if (entry.isDir) wb.inkPrimary else wb.inkSecondary, fontSize = 13.sp, fontWeight = if (entry.isDir) FontWeight.SemiBold else FontWeight.Normal, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                            Text(if (entry.isDir) "DIR" else formatFileSize(entry.size), color = if (entry.isDir) wb.accentText else wb.inkSecondary, fontFamily = FontFamily.Monospace, fontSize = 11.sp)
                        }
                    }
                }
            }
        }

        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            OutlinedButton(onClick = onCancel, border = BorderStroke(1.dp, wb.borderInteractive), shape = RoundedCornerShape(6.dp), modifier = Modifier.weight(1f).height(48.dp)) {
                Text("Cancel", color = wb.inkPrimary)
            }
            Button(
                onClick = { onUseFolder(currentPath) }, enabled = currentPath.isNotBlank() && !loading,
                colors = ButtonDefaults.buttonColors(containerColor = wb.accent, contentColor = wb.onAccent),
                shape = RoundedCornerShape(6.dp), modifier = Modifier.weight(1.8f).height(48.dp)
            ) { Text("Use This Folder", fontWeight = FontWeight.SemiBold) }
        }
    }

    if (showNewFolder) {
        CreateFolderDialog(
            currentPath = currentPath,
            onCreate = { name ->
                showNewFolder = false
                scope.launch { onCreateFolder(currentPath, name).onSuccess { navigateTo(currentPath) }.onFailure { err -> error = err.message ?: "Create folder failed" } }
            },
            onDismiss = { showNewFolder = false }
        )
    }
}

@Composable
private fun PickerChip(label: String, active: Boolean, enabled: Boolean = true, onClick: () -> Unit) {
    val wb = LocalWorkbench.current
    Box(
        modifier = Modifier.height(44.dp).clip(RoundedCornerShape(6.dp))
            .background(if (active) wb.accent else wb.surfaceAlt)
            .border(1.dp, if (active) wb.accent else wb.borderInteractive, RoundedCornerShape(6.dp))
            .clickable(enabled = enabled, onClick = onClick).padding(horizontal = 10.dp),
        contentAlignment = Alignment.Center
    ) {
        Text(label, color = when { !enabled -> wb.inkSecondary.copy(alpha = 0.5f); active -> wb.onAccent; else -> wb.inkPrimary }, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
    }
}
