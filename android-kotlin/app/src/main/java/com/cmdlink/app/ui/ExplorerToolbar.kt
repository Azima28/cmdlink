package com.cmdlink.app.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CheckboxDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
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
import com.cmdlink.app.data.FileSortBy
import com.cmdlink.app.data.FsDrive

@Composable
internal fun ExplorerToolbar(
    filesState: FilesUiState,
    searchExpanded: Boolean,
    onOpenPath: (String) -> Unit,
    onNavigateUp: () -> Unit,
    onSearchChange: (String) -> Unit,
    onSelectSort: (FileSortBy) -> Unit,
    onToggleHidden: () -> Unit
) {
    val wb = LocalWorkbench.current
    val roots = filesState.roots
    val safeShortcuts = remember(roots) {
        roots?.shortcuts?.filterNot { isProtectedSystemPathHint(it.path) }.orEmpty()
    }
    val driveItems = remember(roots) {
        roots?.drives.orEmpty().ifEmpty { listOf(FsDrive(name = "C:", path = "C:\\")) }
    }
    val crumbs = remember(filesState.currentPath) { parseWindowsBreadcrumbs(filesState.currentPath) }
    val crumbListState = rememberLazyListState()
    var showDriveMenu by remember { mutableStateOf(false) }
    var showSortMenu by remember { mutableStateOf(false) }
    val canGoBack = filesState.parentPath != null
    val driveMenuEnabled = roots != null || !filesState.loading

    val activeDriveLabel = remember(filesState.currentPath, roots) {
        roots?.drives?.firstOrNull { filesState.currentPath.startsWith(it.path, ignoreCase = true) }?.name
            ?: crumbs.firstOrNull()?.first
            ?: "Drive"
    }

    LaunchedEffect(crumbs.size) {
        if (crumbs.isNotEmpty()) crumbListState.animateScrollToItem(crumbs.lastIndex)
    }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(wb.surface)
    ) {
        // 1 sleek 44dp Drive-dropdown + Back(<-) + Breadcrumbs + Sort/Hidden bar
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 10.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp)
        ) {
            Box {
                Row(
                    modifier = Modifier
                        .height(44.dp)
                        .clip(RoundedCornerShape(10.dp))
                        .background(wb.surfaceAlt)
                        .clickable(enabled = driveMenuEnabled) { showDriveMenu = true }
                        .padding(horizontal = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(5.dp)
                ) {
                    Icon(CmdIcons.Drive, null, tint = wb.accentText, modifier = Modifier.size(15.dp))
                    Text(
                        text = activeDriveLabel,
                        color = wb.inkPrimary,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1
                    )
                    Icon(CmdIcons.ChevronDown, "Switch drive or shortcut", tint = wb.inkSecondary, modifier = Modifier.size(14.dp))
                }
                DropdownMenu(
                    expanded = showDriveMenu,
                    onDismissRequest = { showDriveMenu = false },
                    containerColor = wb.surface
                ) {
                    if (!roots?.drives.isNullOrEmpty()) {
                        roots?.drives?.forEach { drive ->
                            val active = filesState.currentPath.startsWith(drive.path, ignoreCase = true)
                            DropdownMenuItem(
                                text = {
                                    Text(
                                        text = if (drive.label.isNotBlank()) "${drive.name} (${drive.label})" else drive.name,
                                        color = if (active) wb.accentText else wb.inkPrimary,
                                        fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal
                                    )
                                },
                                onClick = { showDriveMenu = false; onOpenPath(drive.path) }
                            )
                        }
                    } else {
                        DropdownMenuItem(
                            text = {
                                Text(
                                    text = "C: (System Drive)",
                                    color = if (filesState.currentPath.startsWith("C:\\", ignoreCase = true)) wb.accentText else wb.inkPrimary
                                )
                            },
                            onClick = { showDriveMenu = false; onOpenPath("C:\\") }
                        )
                    }
                    if (safeShortcuts.isNotEmpty()) {
                        HorizontalDivider(color = wb.border)
                    }
                    safeShortcuts.forEach { sc ->
                        val active = filesState.currentPath.equals(sc.path, ignoreCase = true)
                        DropdownMenuItem(
                            text = {
                                Text(
                                    text = sc.name,
                                    color = if (active) wb.accentText else wb.inkPrimary,
                                    fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal
                                )
                            },
                            onClick = { showDriveMenu = false; onOpenPath(sc.path) }
                        )
                    }
                }
            }

            IconButton(
                onClick = onNavigateUp,
                enabled = canGoBack,
                modifier = Modifier.size(44.dp)
            ) {
                Icon(
                    imageVector = CmdIcons.ArrowLeft,
                    contentDescription = "Parent folder",
                    tint = if (canGoBack) wb.inkPrimary else wb.inkSecondary.copy(alpha = 0.35f),
                    modifier = Modifier.size(19.dp)
                )
            }

            if (crumbs.isNotEmpty()) {
                LazyRow(
                    state = crumbListState,
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier
                        .weight(1f)
                        .height(44.dp)
                ) {
                    itemsIndexed(crumbs, key = { idx, item -> "${idx}_${item.second}" }) { idx, (label, fullPath) ->
                        val isLast = idx == crumbs.lastIndex
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Box(
                                modifier = Modifier
                                    .height(40.dp)
                                    .clip(RoundedCornerShape(8.dp))
                                    .clickable { onOpenPath(fullPath) }
                                    .padding(horizontal = 6.dp),
                                contentAlignment = Alignment.Center
                            ) {
                                Text(
                                    text = label,
                                    color = if (isLast) wb.accentText else wb.inkSecondary,
                                    fontFamily = FontFamily.Monospace,
                                    fontSize = 12.sp,
                                    fontWeight = if (isLast) FontWeight.SemiBold else FontWeight.Normal,
                                    maxLines = 1
                                )
                            }
                            if (!isLast) {
                                Text("/", color = wb.inkSecondary.copy(alpha = 0.6f), fontFamily = FontFamily.Monospace, fontSize = 12.sp)
                            }
                        }
                    }
                }
            } else {
                val emptyLabel = when {
                    filesState.currentPath.isNotBlank() -> filesState.currentPath
                    filesState.loading -> "Loading drives..."
                    filesState.error != null -> "Select a drive"
                    else -> "Drives"
                }
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .height(44.dp)
                        .clip(RoundedCornerShape(8.dp))
                        .clickable(enabled = driveMenuEnabled) { showDriveMenu = true }
                        .padding(horizontal = 6.dp),
                    contentAlignment = Alignment.CenterStart
                ) {
                    Text(
                        text = emptyLabel,
                        color = wb.inkSecondary,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 12.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis
                    )
                }
            }

            Box {
                IconButton(onClick = { showSortMenu = true }, modifier = Modifier.size(44.dp)) {
                    Icon(CmdIcons.Sort, "Sort and view options", tint = wb.inkSecondary, modifier = Modifier.size(19.dp))
                }
                DropdownMenu(
                    expanded = showSortMenu,
                    onDismissRequest = { showSortMenu = false },
                    containerColor = wb.surface
                ) {
                    listOf(
                        FileSortBy.NAME to "Name",
                        FileSortBy.MODIFIED to "Modified Date",
                        FileSortBy.SIZE to "Size",
                        FileSortBy.TYPE to "Type"
                    ).forEach { (kind, title) ->
                        val selected = filesState.sortBy == kind
                        val dirLabel = if (selected) (if (filesState.sortAscending) " (Asc)" else " (Desc)") else ""
                        DropdownMenuItem(
                            text = {
                                Text(
                                    text = "$title$dirLabel",
                                    color = if (selected) wb.accentText else wb.inkPrimary,
                                    fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal
                                )
                            },
                            onClick = { showSortMenu = false; onSelectSort(kind) }
                        )
                    }
                    HorizontalDivider(color = wb.border)
                    DropdownMenuItem(
                        text = { Text("Show Hidden Files", color = wb.inkPrimary) },
                        trailingIcon = {
                            Checkbox(
                                checked = filesState.showHidden,
                                onCheckedChange = null,
                                colors = CheckboxDefaults.colors(
                                    checkedColor = wb.accent,
                                    checkmarkColor = wb.onAccent,
                                    uncheckedColor = wb.inkSecondary
                                ),
                                modifier = Modifier.size(20.dp)
                            )
                        },
                        onClick = { showSortMenu = false; onToggleHidden() }
                    )
                }
            }
        }

        LazyRow(
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = 10.dp, end = 10.dp, bottom = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically
        ) {
            items(driveItems, key = { it.path }) { drive ->
                val active = filesState.currentPath.isNotBlank() && filesState.error == null &&
                    (filesState.currentPath.startsWith(drive.path, ignoreCase = true) || sameWinPath(filesState.currentPath, drive.path))
                Box(
                    modifier = Modifier
                        .heightIn(min = 40.dp)
                        .widthIn(min = 48.dp)
                        .clip(RoundedCornerShape(8.dp))
                        .background(if (active) wb.accentMuted else wb.surfaceAlt)
                        .border(1.dp, if (active) wb.accent else wb.borderInteractive, RoundedCornerShape(8.dp))
                        .clickable { onOpenPath(drive.path) }
                        .padding(horizontal = 12.dp, vertical = 8.dp),
                    contentAlignment = Alignment.Center
                ) {
                    Text(
                        text = drive.name.ifBlank { drive.path.trimEnd('\\') },
                        color = if (active) wb.accentText else wb.inkPrimary,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 12.sp,
                        fontWeight = if (active) FontWeight.SemiBold else FontWeight.Medium,
                        maxLines = 1,
                        softWrap = false
                    )
                }
            }
        }

        AnimatedVisibility(visible = searchExpanded || filesState.searchQuery.isNotEmpty()) {
            OutlinedTextField(
                value = filesState.searchQuery,
                onValueChange = onSearchChange,
                placeholder = { Text("Filter current folder...", fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                leadingIcon = { Icon(CmdIcons.Search, null, tint = wb.inkSecondary, modifier = Modifier.size(18.dp)) },
                trailingIcon = if (filesState.searchQuery.isNotEmpty()) {
                    {
                        IconButton(onClick = { onSearchChange("") }, modifier = Modifier.size(44.dp)) {
                            Icon(CmdIcons.Close, "Clear filter", tint = wb.inkSecondary, modifier = Modifier.size(16.dp))
                        }
                    }
                } else null,
                singleLine = true,
                shape = RoundedCornerShape(12.dp),
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = 12.dp, end = 12.dp, bottom = 8.dp),
                colors = OutlinedTextFieldDefaults.colors(
                    focusedBorderColor = wb.accent,
                    unfocusedBorderColor = wb.borderInteractive,
                    focusedTextColor = wb.inkPrimary,
                    unfocusedTextColor = wb.inkPrimary,
                    cursorColor = wb.accent
                )
            )
        }

        HorizontalDivider(thickness = 0.5.dp, color = wb.border.copy(alpha = 0.7f))
    }
}
