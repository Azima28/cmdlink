package com.cmdlink.app.data

data class HostConnection(
    val host: String,
    val port: Int = 9876,
    val pin: String,
    val hostName: String = "",
    val altHost: String = "",
    val irohNodeId: String = "",
    val irohRelayUrl: String = "",
    val activeRoute: String = "lan",
    val irohLocalPort: Int = 0
) {
    val baseHttpUrl: String get() = "http://$host:$port"
    val baseWsUrl: String get() = "ws://$host:$port"
    val isIrohRoute: Boolean get() = activeRoute == "iroh" && irohLocalPort > 0
}

data class VerifyInfo(
    val hostName: String,
    val lanIp: String,
    val tailscaleIp: String,
    val port: Int = 9876,
    val irohNodeId: String = "",
    val irohRelayUrl: String = "",
    val irohReady: Boolean = false,
    val tailscaleStatus: String = "not_installed",
    val tailscaleUnattended: Boolean = false,
    val startupMode: String = "off",
    val version: String = "",
    val windowsUser: String = "",
    val sessionId: Int = 0,
    val sessionStation: String = "",
    val sessionState: String = "",
    val isRdp: Boolean = false,
    val targetSessionMode: String = "auto",
    val canSwitchSession: Boolean = false
)

data class WindowsUserSession(
    val sessionId: Int,
    val userName: String,
    val domain: String,
    val station: String,
    val state: String,
    val isRdp: Boolean,
    val isCurrent: Boolean,
    val homeDir: String
)

data class WindowsSessionsResult(
    val currentSessionId: Int,
    val currentUser: String,
    val currentStation: String,
    val currentState: String,
    val isRdp: Boolean,
    val targetMode: String,
    val canSwitch: Boolean,
    val sessions: List<WindowsUserSession>
)

data class DiscoveredHost(
    val name: String,
    val ip: String,
    val tailscaleIp: String,
    val port: Int,
    val version: String,
    val irohNodeId: String = "",
    val irohRelayUrl: String = ""
)

data class SessionInfo(
    val id: String,
    val kind: String,
    val title: String,
    val shell: String,
    val pid: Int,
    val hostType: String,
    val visible: Boolean,
    val alive: Boolean,
    val attached: Boolean,
    val exitCode: Int?,
    val cols: Int,
    val rows: Int,
    val preview: String,
    val processes: List<String>,
    val isSelf: Boolean
) {
    val isExternal: Boolean get() = kind == "external" || kind == "attached"
    val hostBadge: String
        get() = when (hostType) {
            "conpty" -> "PTY"
            "windows_terminal" -> "WinTerm"
            "window" -> "Window"
            else -> "ConHost"
        }
}

enum class ShellPreset(val id: String, val label: String, val detail: String) {
    CMD("cmd", "CMD", "Command Prompt"),
    POWERSHELL("powershell", "PowerShell", "Windows PowerShell"),
    PWSH("pwsh", "PS 7", "PowerShell Core"),
    GITBASH("gitbash", "Git Bash", "Git for Windows"),
    WSL("wsl", "WSL", "Linux Subsystem")
}

enum class LaunchMode(val id: String, val label: String, val detail: String) {
    PTY("pty", "Background PTY", "Full ANSI & resize, lowest RAM"),
    WINDOW("window", "Visible Window", "Opens CMD window on laptop screen")
}

sealed class WsIncoming {
    data class Snapshot(
        val data: String,
        val mode: String,
        val title: String,
        val cols: Int,
        val rows: Int,
        val alive: Boolean,
        val historyStartOffset: Long = 0L,
        val hasMoreHistory: Boolean = false
    ) : WsIncoming()

    data class Output(val data: String) : WsIncoming()

    data class Screen(
        val text: String,
        val title: String,
        val cols: Int,
        val rows: Int,
        val cursorX: Int,
        val cursorY: Int,
        val historyStartOffset: Long = 0L,
        val hasMoreHistory: Boolean = false
    ) : WsIncoming()

    data class HistoryChunk(
        val data: String,
        val startOffset: Long,
        val endOffset: Long,
        val hasMore: Boolean,
        val mode: String
    ) : WsIncoming()

    data class Exited(val code: Int?) : WsIncoming()
    data class Error(val message: String) : WsIncoming()
    data object Pong : WsIncoming()
    data object Connected : WsIncoming()
    data class Disconnected(val reason: String) : WsIncoming()
}
