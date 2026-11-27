package com.cmdlink.app.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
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
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.cmdlink.app.data.SavedLaptop

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FleetScreen(
    state: AppUiState,
    filteredDevices: List<SavedLaptop>,
    onOpenQrScanner: () -> Unit,
    onPastePairLink: () -> Unit,
    onQuickConnect: (String) -> Boolean,
    onConnectSavedLaptop: (SavedLaptop, AppScreen?) -> Unit,
    onToggleFavorite: (SavedLaptop) -> Unit,
    onUpdateDeviceMeta: (id: String, alias: String, groupId: String, isFavorite: Boolean, notes: String) -> Unit,
    onRemoveSavedLaptop: (String) -> Unit,
    onSelectGroup: (String) -> Unit,
    onSearchChange: (String) -> Unit,
    onAddGroup: (String) -> Unit,
    onRenameGroup: (id: String, name: String) -> Unit,
    onDeleteGroup: (id: String) -> Unit,
    onProbeFleet: () -> Unit,
    onHostChange: (String) -> Unit,
    onPortChange: (String) -> Unit,
    onPinChange: (String) -> Unit,
    onScanWifi: () -> Unit,
    onSelectAddress: (ip: String, port: Int, name: String) -> Unit,
    onConnectManual: () -> Unit,
    onCopyBanner: (String) -> Unit,
    onToggleTheme: () -> Unit
) {
    val wb = LocalWorkbench.current
    val clipboard = LocalClipboardManager.current
    var showAddSheet by remember { mutableStateOf(false) }
    var addSheetManualStart by remember { mutableStateOf(false) }
    var quickInput by remember { mutableStateOf("") }
    var searchVisible by remember { mutableStateOf(false) }
    var editingDevice by remember { mutableStateOf<SavedLaptop?>(null) }
    var infoDevice by remember { mutableStateOf<SavedLaptop?>(null) }
    var removeTarget by remember { mutableStateOf<SavedLaptop?>(null) }
    var showGroupManager by remember { mutableStateOf(false) }

    BackHandler(enabled = searchVisible || state.deviceSearchQuery.isNotEmpty()) {
        searchVisible = false
        if (state.deviceSearchQuery.isNotEmpty()) onSearchChange("")
    }

    val onlineCount = remember(state.savedLaptops, state.deviceStatuses) {
        state.savedLaptops.count { state.deviceStatuses[it.id]?.status?.isOnline == true }
    }
    val favoriteCount = remember(state.savedLaptops) {
        state.savedLaptops.count { it.isFavorite }
    }
    val groupCounts = remember(state.savedLaptops) {
        state.savedLaptops.groupingBy { it.groupId }.eachCount()
    }
    val groupNames = remember(state.deviceGroups) { state.deviceGroups.associate { it.id to it.name } }
    val subtitle = when {
        state.savedLaptops.isEmpty() -> "Ready to pair a PC"
        state.probingFleet && onlineCount == 0 -> "Checking ${state.savedLaptops.size} PC(s)..."
        onlineCount == 0 -> "${state.savedLaptops.size} saved - none online"
        else -> "$onlineCount of ${state.savedLaptops.size} online"
    }

    fun triggerQuickConnect() {
        val raw = quickInput.trim()
        if (raw.isEmpty()) {
            onOpenQrScanner()
            return
        }
        val started = onQuickConnect(raw)
        if (started) {
            quickInput = ""
        } else {
            addSheetManualStart = true
            showAddSheet = true
        }
    }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(wb.canvas)
            .statusBarsPadding()
            .imePadding()
    ) {
        Column(modifier = Modifier.fillMaxSize()) {
            // Clean 56dp top bar: CmdLink badge + title/subtitle + 3 icons ONLY
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(56.dp)
                    .padding(start = 16.dp, end = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween
            ) {
                Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.weight(1f)) {
                    Box(
                        modifier = Modifier
                            .size(36.dp)
                            .clip(RoundedCornerShape(10.dp))
                            .background(wb.accentMuted),
                        contentAlignment = Alignment.Center
                    ) {
                        Icon(CmdIcons.Terminal, null, tint = wb.accentText, modifier = Modifier.size(18.dp))
                    }
                    Spacer(Modifier.width(12.dp))
                    Column {
                        Text(
                            text = "CmdLink",
                            color = wb.inkPrimary,
                            fontSize = 18.sp,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1
                        )
                        Text(
                            text = subtitle,
                            color = if (onlineCount > 0) wb.liveText else wb.inkSecondary,
                            fontSize = 12.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis
                        )
                    }
                }

                Row(verticalAlignment = Alignment.CenterVertically) {
                    IconButton(
                        onClick = {
                            if (searchVisible && state.deviceSearchQuery.isNotEmpty()) onSearchChange("")
                            searchVisible = !searchVisible
                        },
                        modifier = Modifier.size(44.dp)
                    ) {
                        Icon(
                            imageVector = CmdIcons.Search,
                            contentDescription = "Search devices",
                            tint = if (searchVisible || state.deviceSearchQuery.isNotEmpty()) wb.accentText else wb.inkSecondary,
                            modifier = Modifier.size(20.dp)
                        )
                    }
                    IconButton(onClick = onProbeFleet, modifier = Modifier.size(44.dp)) {
                        Icon(CmdIcons.Refresh, "Refresh device status", tint = wb.inkSecondary, modifier = Modifier.size(20.dp))
                    }
                    IconButton(onClick = onToggleTheme, modifier = Modifier.size(44.dp)) {
                        Icon(
                            imageVector = if (wb.isDark) CmdIcons.Sun else CmdIcons.Moon,
                            contentDescription = "Switch theme",
                            tint = wb.inkSecondary,
                            modifier = Modifier.size(20.dp)
                        )
                    }
                }
            }

            LazyColumn(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f),
                contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 92.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                // Sleek Quick-Connect pill directly under top bar
                item(key = "quick_connect_pill") {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(48.dp)
                            .clip(RoundedCornerShape(24.dp))
                            .background(wb.surfaceAlt)
                            .padding(start = 16.dp, end = 6.dp),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Icon(
                            imageVector = CmdIcons.LinkPaste,
                            contentDescription = null,
                            tint = wb.inkSecondary,
                            modifier = Modifier.size(17.dp)
                        )
                        Spacer(Modifier.width(10.dp))
                        BasicTextField(
                            value = quickInput,
                            onValueChange = { next ->
                                quickInput = next
                                if (next.contains("cmdlink://pair", ignoreCase = true)) {
                                    if (onQuickConnect(next)) quickInput = ""
                                }
                            },
                            singleLine = true,
                            textStyle = TextStyle(color = wb.inkPrimary, fontSize = 13.sp),
                            cursorBrush = SolidColor(wb.accent),
                            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Go),
                            keyboardActions = KeyboardActions(onGo = { triggerQuickConnect() }),
                            modifier = Modifier.weight(1f),
                            decorationBox = { inner ->
                                if (quickInput.isEmpty()) {
                                    Text(
                                        text = "Scan QR, paste cmdlink://, or IP...",
                                        color = wb.inkSecondary,
                                        fontSize = 13.sp,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis
                                    )
                                }
                                inner()
                            }
                        )
                        if (quickInput.isNotEmpty()) {
                            IconButton(
                                onClick = { triggerQuickConnect() },
                                enabled = !state.connecting,
                                modifier = Modifier.size(40.dp)
                            ) {
                                Icon(CmdIcons.Send, "Quick connect", tint = wb.accentText, modifier = Modifier.size(18.dp))
                            }
                        }
                        IconButton(
                            onClick = onOpenQrScanner,
                            enabled = !state.connecting,
                            modifier = Modifier.size(40.dp)
                        ) {
                            Icon(CmdIcons.QrScan, "Scan QR code", tint = wb.accentText, modifier = Modifier.size(19.dp))
                        }
                    }
                }

                if (state.connecting) {
                    item(key = "connecting_banner") {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(14.dp))
                                .background(wb.accentMuted)
                                .padding(horizontal = 14.dp, vertical = 12.dp),
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            CircularProgressIndicator(modifier = Modifier.size(16.dp), strokeWidth = 2.dp, color = wb.accentText)
                            Spacer(Modifier.width(10.dp))
                            Text(
                                text = "Connecting to ${state.connectingLabel.ifBlank { "PC" }}...",
                                color = wb.inkPrimary,
                                fontSize = 13.sp,
                                fontWeight = FontWeight.Medium
                            )
                        }
                    }
                }

                if (state.connectError != null) {
                    item(key = "connect_error") {
                        Box(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(14.dp))
                                .background(wb.danger.copy(alpha = 0.14f))
                                .padding(12.dp)
                        ) {
                            Text(state.connectError, color = wb.danger, fontSize = 13.sp, lineHeight = 18.sp)
                        }
                    }
                }

                if (state.savedLaptops.isNotEmpty() && (searchVisible || state.deviceSearchQuery.isNotEmpty())) {
                    item(key = "search_bar") {
                        OutlinedTextField(
                            value = state.deviceSearchQuery,
                            onValueChange = onSearchChange,
                            placeholder = { Text("Search saved PCs...", fontSize = 13.sp) },
                            leadingIcon = { Icon(CmdIcons.Search, null, tint = wb.inkSecondary, modifier = Modifier.size(18.dp)) },
                            trailingIcon = if (state.deviceSearchQuery.isNotEmpty()) {
                                {
                                    IconButton(onClick = { onSearchChange("") }, modifier = Modifier.size(44.dp)) {
                                        Icon(CmdIcons.Close, "Clear search", tint = wb.inkSecondary, modifier = Modifier.size(16.dp))
                                    }
                                }
                            } else null,
                            singleLine = true,
                            shape = RoundedCornerShape(14.dp),
                            modifier = Modifier.fillMaxWidth(),
                            colors = OutlinedTextFieldDefaults.colors(
                                focusedBorderColor = wb.accent,
                                unfocusedBorderColor = wb.borderInteractive,
                                focusedTextColor = wb.inkPrimary,
                                unfocusedTextColor = wb.inkPrimary,
                                cursorColor = wb.accent
                            )
                        )
                    }
                }

                if (state.savedLaptops.isNotEmpty()) {
                    item(key = "group_filters") {
                        LazyRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            item(key = "grp_all") {
                                GroupFilterChip("All (${state.savedLaptops.size})", state.selectedGroupId == "all", { onSelectGroup("all") }, { showGroupManager = true })
                            }
                            if (favoriteCount > 0 || state.selectedGroupId == "favorites") {
                                item(key = "grp_fav") {
                                    GroupFilterChip("Favorites ($favoriteCount)", state.selectedGroupId == "favorites", { onSelectGroup("favorites") }, { showGroupManager = true })
                                }
                            }
                            items(state.deviceGroups, key = { it.id }) { grp ->
                                val count = groupCounts[grp.id] ?: 0
                                if (count > 0 || state.deviceGroups.size > 1 || state.selectedGroupId == grp.id) {
                                    GroupFilterChip("${grp.name} ($count)", state.selectedGroupId == grp.id, { onSelectGroup(grp.id) }, { showGroupManager = true })
                                }
                            }
                            item(key = "grp_manage") {
                                Row(
                                    modifier = Modifier
                                        .height(44.dp)
                                        .clip(RoundedCornerShape(22.dp))
                                        .background(wb.surface)
                                        .clickable { showGroupManager = true }
                                        .padding(horizontal = 14.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(6.dp)
                                ) {
                                    Icon(CmdIcons.Group, null, tint = wb.inkSecondary, modifier = Modifier.size(15.dp))
                                    Text("Groups", color = wb.inkSecondary, fontSize = 13.sp, fontWeight = FontWeight.Medium)
                                }
                            }
                        }
                    }

                    if (filteredDevices.isEmpty()) {
                        item(key = "empty_filter") {
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clip(RoundedCornerShape(16.dp))
                                    .background(wb.surface)
                                    .padding(24.dp),
                                horizontalAlignment = Alignment.CenterHorizontally,
                                verticalArrangement = Arrangement.spacedBy(10.dp)
                            ) {
                                Text("No matching PCs", color = wb.inkPrimary, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
                                Text("Clear search or switch back to All.", color = wb.inkSecondary, fontSize = 13.sp)
                                OutlinedButton(
                                    onClick = { onSelectGroup("all"); onSearchChange("") },
                                    border = BorderStroke(1.dp, wb.borderInteractive),
                                    modifier = Modifier.height(44.dp)
                                ) {
                                    Text("Show All PCs", color = wb.accentText, fontWeight = FontWeight.SemiBold)
                                }
                            }
                        }
                    } else {
                        items(filteredDevices, key = { it.id }) { laptop ->
                            DeviceCard(
                                laptop = laptop,
                                groupName = groupNames[laptop.groupId] ?: "General",
                                runtimeStatus = state.deviceStatuses[laptop.id],
                                enabled = !state.connecting,
                                onConnect = { onConnectSavedLaptop(laptop, null) },
                                onDirectScreen = { onConnectSavedLaptop(laptop, AppScreen.REMOTE_SCREEN) },
                                onDirectTerminal = { onConnectSavedLaptop(laptop, AppScreen.TERMINAL) },
                                onDirectFiles = { onConnectSavedLaptop(laptop, AppScreen.FILES) },
                                onToggleFavorite = { onToggleFavorite(laptop) },
                                onEdit = { editingDevice = laptop },
                                onShowInfo = { infoDevice = laptop },
                                onRemove = { removeTarget = laptop }
                            )
                        }
                    }
                } else {
                    item(key = "welcome_card") {
                        WelcomeOnboardingCard(
                            connecting = state.connecting,
                            onScanQr = onOpenQrScanner,
                            onMoreOptions = { addSheetManualStart = false; showAddSheet = true }
                        )
                    }
                }
            }
        }

        ExtendedFloatingActionButton(
            onClick = { if (!state.connecting) { addSheetManualStart = false; showAddSheet = true } },
            icon = { Icon(CmdIcons.Plus, null, modifier = Modifier.size(18.dp)) },
            text = { Text("Add PC", fontWeight = FontWeight.SemiBold) },
            containerColor = wb.accent,
            contentColor = wb.onAccent,
            shape = RoundedCornerShape(16.dp),
            modifier = Modifier
                .align(Alignment.BottomEnd)
                .navigationBarsPadding()
                .padding(end = 16.dp, bottom = 16.dp)
        )
    }

    if (showAddSheet) {
        val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
        ModalBottomSheet(
            onDismissRequest = { showAddSheet = false },
            sheetState = sheetState,
            containerColor = wb.surface,
            contentColor = wb.inkPrimary,
            shape = RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp),
            modifier = Modifier.statusBarsPadding()
        ) {
            SyncSheetSystemBars(statusDark = wb.isDark, navDark = wb.isDark)
            AddDeviceSheetContent(
                state = state,
                initialShowManual = addSheetManualStart,
                onScanQr = { showAddSheet = false; onOpenQrScanner() },
                onPasteLink = { showAddSheet = false; onPastePairLink() },
                onScanWifi = onScanWifi,
                onPickNearby = onSelectAddress,
                onHostChange = onHostChange,
                onPortChange = onPortChange,
                onPinChange = onPinChange,
                onConnectManual = { showAddSheet = false; onConnectManual() }
            )
        }
    }

    editingDevice?.let { t -> EditDeviceDialog(t, state.deviceGroups, { a, g, f, n -> onUpdateDeviceMeta(t.id, a, g, f, n); editingDevice = null }) { editingDevice = null } }
    infoDevice?.let { t -> DeviceInfoDialog(t, state.deviceStatuses[t.id], groupNames[t.groupId] ?: "General", { l, v -> clipboard.setText(AnnotatedString(v)); onCopyBanner("Copied $l") }) { infoDevice = null } }
    removeTarget?.let { t -> ConfirmRemoveDeviceDialog(t, { onRemoveSavedLaptop(t.id); removeTarget = null }) { removeTarget = null } }
    if (showGroupManager) GroupManagerDialog(state.deviceGroups, state.savedLaptops, onAddGroup, onRenameGroup, onDeleteGroup) { showGroupManager = false }
}
