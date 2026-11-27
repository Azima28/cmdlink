package com.cmdlink.app.ui

import androidx.compose.ui.graphics.ImageBitmap
import com.cmdlink.app.data.DeviceGroup
import com.cmdlink.app.data.DeviceRuntimeStatus
import com.cmdlink.app.data.DiscoveredHost
import com.cmdlink.app.data.FileClipboard
import com.cmdlink.app.data.FileSortBy
import com.cmdlink.app.data.FsEntry
import com.cmdlink.app.data.FsPreview
import com.cmdlink.app.data.FsRoots
import com.cmdlink.app.data.HostConnection
import com.cmdlink.app.data.IrohPathInfo
import com.cmdlink.app.data.SavedLaptop
import com.cmdlink.app.data.SessionInfo
import com.cmdlink.app.data.VerifyInfo
import com.cmdlink.app.data.WindowsUserSession
import com.cmdlink.app.terminal.TerminalLinesSnapshot

enum class AppScreen {
    FLEET,
    QR_SCANNER,
    DEVICE_HUB,
    SCREEN_PREVIEW,
    REMOTE_SCREEN,
    FILES,
    TERMINAL;

    fun toLandingKey(): String = when (this) {
        FILES -> "files"
        TERMINAL -> "terminal"
        else -> "screen"
    }

    companion object {
        fun fromLandingKey(raw: String): AppScreen = when (raw.lowercase()) {
            "files" -> FILES
            "terminal" -> TERMINAL
            else -> SCREEN_PREVIEW
        }
    }
}

data class ScreenPreviewState(
    val bitmap: ImageBitmap? = null,
    val nativeWidth: Int = 0,
    val nativeHeight: Int = 0,
    val monitorCount: Int = 1,
    val hostState: String = "ok",
    val hostDetail: String = "",
    val loading: Boolean = false,
    val error: String? = null,
    val lastUpdatedMs: Long = 0L
)

data class FilesUiState(
    val roots: FsRoots? = null,
    val currentPath: String = "",
    val parentPath: String? = null,
    val rawEntries: List<FsEntry> = emptyList(),
    val entries: List<FsEntry> = emptyList(),
    val loading: Boolean = false,
    val error: String? = null,
    val searchQuery: String = "",
    val sortBy: FileSortBy = FileSortBy.NAME,
    val sortAscending: Boolean = true,
    val showHidden: Boolean = false,
    val clipboard: FileClipboard? = null,
    val previewLoading: Boolean = false,
    val previewError: String? = null,
    val activePreview: FsPreview? = null
)

data class AppUiState(
    val screen: AppScreen = AppScreen.FLEET,
    val preferredLandingTab: AppScreen = AppScreen.SCREEN_PREVIEW,
    val remoteReturnScreen: AppScreen = AppScreen.DEVICE_HUB,
    val autoEnterPreferredMode: Boolean = false,
    val hasSeenRdGestureGuide: Boolean = false,
    val darkTheme: Boolean = true,
    val fontSp: Float = 12.5f,
    val wordWrap: Boolean = true,
    val autoScroll: Boolean = true,
    val screenPreview: ScreenPreviewState = ScreenPreviewState(),

    // Fleet & Multi-Device Groups
    val savedLaptops: List<SavedLaptop> = emptyList(),
    val deviceGroups: List<DeviceGroup> = emptyList(),
    val deviceStatuses: Map<String, DeviceRuntimeStatus> = emptyMap(),
    val selectedGroupId: String = "all",
    val deviceSearchQuery: String = "",
    val probingFleet: Boolean = false,
    val localTailscaleActive: Boolean = false,
    val hostInput: String = "",
    val portInput: String = "9876",
    val pinInput: String = "",
    val connecting: Boolean = false,
    val connectingLabel: String = "",
    val connectError: String? = null,
    val scanningWifi: Boolean = false,
    val scanAttempted: Boolean = false,
    val discoveredHosts: List<DiscoveredHost> = emptyList(),
    val activeConnection: HostConnection? = null,
    val activeHostStatus: VerifyInfo? = null,
    val activePathInfo: IrohPathInfo? = null,
    val activeRttMs: Long = -1L,

    // Sessions state (used in Terminal switcher & PC Windows sheet)
    val hostName: String = "",
    val sessions: List<SessionInfo> = emptyList(),
    val loadingSessions: Boolean = false,
    val sessionsError: String? = null,
    val includeHidden: Boolean = false,
    val autoRefreshEnabled: Boolean = true,
    val creatingSession: Boolean = false,
    val openWindowsSheetToken: Int = 0,

    // Multi-user Windows sessions state
    val windowsSessions: List<WindowsUserSession> = emptyList(),
    val winSessionTargetMode: String = "auto",
    val loadingWinSessions: Boolean = false,
    val switchingWinSession: Boolean = false,
    val winSessionsError: String? = null,
    val winSessionSheetOpen: Boolean = false,

    // File Explorer screen
    val filesState: FilesUiState = FilesUiState(),

    // Active terminal screen
    val activeSession: SessionInfo? = null,
    val terminalSnapshot: TerminalLinesSnapshot = TerminalLinesSnapshot.EMPTY,
    val hasMoreTerminalHistory: Boolean = false,
    val loadingTerminalHistory: Boolean = false,
    val historyAutoLoadPaused: Boolean = false,
    val terminalTitle: String = "",
    val terminalMode: String = "stream",
    val wsConnected: Boolean = false,
    val wsStatus: String = "Disconnected",
    val sessionAlive: Boolean = true,
    val directKeyMode: Boolean = false,
    val commandHistory: List<String> = emptyList(),
    val snippets: List<String> = emptyList(),

    // Global banner
    val bannerMessage: String? = null,
    val bannerSeq: Long = 0L
)
