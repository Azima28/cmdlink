package com.cmdlink.app.ui

import com.cmdlink.app.data.CmdLinkClient
import com.cmdlink.app.data.IrohBridge
import com.cmdlink.app.data.LaunchMode
import com.cmdlink.app.data.SessionInfo
import com.cmdlink.app.data.ShellPreset
import com.cmdlink.app.terminal.TerminalLinesSnapshot
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class SessionFlowController(
    private val client: CmdLinkClient,
    private val terminal: TerminalController,
    private val scope: CoroutineScope,
    private val currentState: () -> AppUiState,
    private val updateState: ((AppUiState) -> AppUiState) -> Unit,
    private val onBanner: (String) -> Unit,
    private val onBeforeOpenSession: () -> Unit = {}
) {
    private var autoRefreshJob: Job? = null
    private var telemetryJob: Job? = null
    var sessionsSheetOpen: Boolean = false
        private set

    fun setSessionsSheetOpen(open: Boolean) {
        sessionsSheetOpen = open
        if (open) {
            refreshSessions(false)
            if (currentState().autoRefreshEnabled) startAutoRefreshLoop()
        } else if (currentState().activeSession != null) {
            stopAutoRefreshLoop()
        }
    }

    fun refreshSessions(silent: Boolean = false) {
        val conn = currentState().activeConnection ?: return
        scope.launch {
            if (!silent) updateState { it.copy(loadingSessions = true, sessionsError = null) }
            client.listSessions(conn, currentState().includeHidden)
                .onSuccess { (name, list) ->
                    updateState { cur ->
                        val active = cur.activeSession?.let { a -> list.find { it.id == a.id } ?: a }
                        cur.copy(
                            hostName = cur.hostName.ifBlank { name },
                            sessions = list,
                            activeSession = active,
                            loadingSessions = false,
                            sessionsError = null
                        )
                    }
                }
                .onFailure { err ->
                    if (!silent || currentState().sessions.isEmpty()) {
                        updateState {
                            it.copy(
                                loadingSessions = false,
                                sessionsError = err.message ?: "Failed to load sessions"
                            )
                        }
                    }
                }
            if (!silent) {
                client.fetchStatus(conn).onSuccess { st ->
                    updateState { it.copy(activeHostStatus = st) }
                }
            }
        }
    }

    fun refreshActiveTelemetry() {
        val conn = currentState().activeConnection ?: return
        scope.launch {
            if (conn.activeRoute == "iroh" && conn.irohNodeId.isNotBlank()) {
                val info = withContext(Dispatchers.IO) { IrohBridge.getPathInfo(conn.irohNodeId) }
                if (info != null) {
                    updateState { cur ->
                        cur.copy(
                            activePathInfo = info,
                            activeRttMs = if (info.rttMs > 0L) info.rttMs else cur.activeRttMs
                        )
                    }
                }
            } else {
                val start = System.currentTimeMillis()
                client.fetchStatus(conn).onSuccess { st ->
                    updateState {
                        it.copy(
                            activeHostStatus = st,
                            activeRttMs = (System.currentTimeMillis() - start).coerceAtLeast(1L)
                        )
                    }
                }
            }
        }
    }

    fun createNewSession(shell: ShellPreset, mode: LaunchMode, cwd: String) {
        val conn = currentState().activeConnection ?: return
        scope.launch {
            updateState { it.copy(creatingSession = true) }
            client.createSession(
                conn,
                shell.id,
                mode.id,
                cwd.ifBlank { null },
                terminal.viewportCols,
                terminal.viewportRows
            ).onSuccess { session ->
                updateState { it.copy(creatingSession = false) }
                refreshSessions(true)
                openSession(session)
            }.onFailure { err ->
                updateState {
                    it.copy(
                        creatingSession = false,
                        bannerMessage = err.message ?: "Launch failed",
                        bannerSeq = it.bannerSeq + 1L
                    )
                }
            }
        }
    }

    fun openSession(session: SessionInfo) {
        val conn = currentState().activeConnection ?: return
        onBeforeOpenSession()
        if (!sessionsSheetOpen) stopAutoRefreshLoop()
        val mode = if (session.kind == "pty") "stream" else "screen"
        terminal.setVisible(true)
        updateState {
            it.copy(
                screen = AppScreen.TERMINAL,
                activeSession = session,
                terminalTitle = session.title.ifBlank { "${session.shell} (${session.pid})" },
                terminalMode = mode,
                terminalSnapshot = TerminalLinesSnapshot.EMPTY,
                hasMoreTerminalHistory = false,
                loadingTerminalHistory = false,
                historyAutoLoadPaused = false,
                wsConnected = false,
                wsStatus = "Connecting...",
                sessionAlive = session.alive
            )
        }
        terminal.open(conn, session.id, mode)
    }

    fun exitSessionToList() {
        val conn = currentState().activeConnection
        terminal.close(clearSessionKey = true)
        terminal.setVisible(true)
        updateState {
            it.copy(
                activeSession = null,
                terminalSnapshot = TerminalLinesSnapshot.EMPTY,
                hasMoreTerminalHistory = false,
                loadingTerminalHistory = false,
                historyAutoLoadPaused = false,
                wsConnected = false,
                wsStatus = "Disconnected"
            )
        }
        if (conn != null) {
            refreshSessions(silent = false)
            if (currentState().autoRefreshEnabled) startAutoRefreshLoop()
        }
    }

    fun sendPastedText(rawText: String, submitWithEnter: Boolean = false) {
        terminal.sendPastedText(rawText, submitWithEnter)
        if (!rawText.contains('\n') && rawText.isNotBlank()) {
            updateState { cur ->
                cur.copy(commandHistory = (listOf(rawText) + cur.commandHistory.filterNot { it == rawText }).take(30))
            }
        }
    }

    fun sendCommandLine(command: String) {
        if (command.isEmpty()) {
            terminal.sendRaw("\r")
            return
        }
        val useBracketed = command.contains('\n') || command.length > 200
        terminal.sendPastedText(command, submitWithEnter = true, useBracketedPaste = useBracketed)
        if (command.isNotBlank()) {
            updateState { cur ->
                cur.copy(commandHistory = (listOf(command) + cur.commandHistory.filterNot { it == command }).take(30))
            }
        }
    }

    fun sendSignal(signal: String, targetSessionId: String? = null) {
        if (targetSessionId == null && terminal.sendSignal(signal)) return
        val conn = currentState().activeConnection ?: return
        val sid = targetSessionId ?: currentState().activeSession?.id ?: return
        scope.launch {
            client.sendSignal(conn, sid, signal).onFailure { onBanner(it.message ?: "Signal failed") }
        }
    }

    fun focusSessionOnLaptop(sessionId: String) {
        val conn = currentState().activeConnection ?: return
        scope.launch {
            client.focusSession(conn, sessionId)
                .onSuccess { onBanner("Focused window on laptop") }
                .onFailure { onBanner(it.message ?: "Focus failed") }
        }
    }

    fun closeOrKillSession(session: SessionInfo, killExternal: Boolean) {
        val conn = currentState().activeConnection ?: return
        scope.launch {
            val wasActive = currentState().activeSession?.id == session.id
            if (wasActive) terminal.close(clearSessionKey = true)
            client.closeSession(conn, session.id, killExternal).onSuccess {
                val verb = if (session.isExternal && !killExternal) "Detached" else "Closed"
                updateState {
                    it.copy(
                        activeSession = if (wasActive) null else it.activeSession,
                        terminalSnapshot = if (wasActive) TerminalLinesSnapshot.EMPTY else it.terminalSnapshot,
                        hasMoreTerminalHistory = if (wasActive) false else it.hasMoreTerminalHistory,
                        loadingTerminalHistory = if (wasActive) false else it.loadingTerminalHistory,
                        historyAutoLoadPaused = if (wasActive) false else it.historyAutoLoadPaused,
                        wsConnected = if (wasActive) false else it.wsConnected,
                        bannerMessage = "$verb ${session.title}",
                        bannerSeq = it.bannerSeq + 1L
                    )
                }
                refreshSessions(false)
                val st = currentState()
                if (wasActive && st.screen == AppScreen.TERMINAL && st.autoRefreshEnabled) {
                    startAutoRefreshLoop()
                }
            }.onFailure { onBanner(it.message ?: "Action failed") }
        }
    }

    fun startAutoRefreshLoop() {
        autoRefreshJob?.cancel()
        autoRefreshJob = scope.launch {
            while (isActive) {
                val st = currentState()
                if (st.screen != AppScreen.TERMINAL || (st.activeSession != null && !sessionsSheetOpen) || !st.autoRefreshEnabled) break
                delay(4000)
                val now = currentState()
                if (now.screen == AppScreen.TERMINAL && (now.activeSession == null || sessionsSheetOpen) && now.autoRefreshEnabled) {
                    refreshSessions(true)
                }
            }
        }
    }

    fun stopAutoRefreshLoop() {
        autoRefreshJob?.cancel()
        autoRefreshJob = null
    }

    fun startTelemetryLoop() {
        telemetryJob?.cancel()
        telemetryJob = scope.launch {
            while (isActive) {
                val st = currentState()
                if (st.screen != AppScreen.REMOTE_SCREEN || st.activeConnection == null) break
                delay(3500)
                val now = currentState()
                if (now.screen == AppScreen.REMOTE_SCREEN && now.activeConnection?.activeRoute == "iroh") {
                    refreshActiveTelemetry()
                }
            }
        }
    }

    fun stopTelemetryLoop() {
        telemetryJob?.cancel()
        telemetryJob = null
    }

    fun openWinSessionSheet() {
        updateState { it.copy(winSessionSheetOpen = true, winSessionsError = null) }
        refreshWindowsSessions(silent = false)
    }

    fun closeWinSessionSheet() {
        updateState { it.copy(winSessionSheetOpen = false) }
    }

    fun refreshWindowsSessions(silent: Boolean = false) {
        val conn = currentState().activeConnection ?: return
        scope.launch {
            if (!silent) updateState { it.copy(loadingWinSessions = true, winSessionsError = null) }
            client.listWindowsSessions(conn)
                .onSuccess { res ->
                    updateState { cur ->
                        val nextInfo = cur.activeHostStatus?.copy(
                            windowsUser = res.currentUser, sessionId = res.currentSessionId,
                            sessionStation = res.currentStation, sessionState = res.currentState,
                            isRdp = res.isRdp, targetSessionMode = res.targetMode, canSwitchSession = res.canSwitch
                        )
                        cur.copy(
                            windowsSessions = res.sessions, winSessionTargetMode = res.targetMode,
                            activeHostStatus = nextInfo ?: cur.activeHostStatus,
                            loadingWinSessions = false, winSessionsError = null
                        )
                    }
                }
                .onFailure { err ->
                    if (!silent) {
                        updateState { it.copy(loadingWinSessions = false, winSessionsError = err.message ?: "Failed to list Windows sessions") }
                    }
                }
        }
    }

    fun switchWindowsSession(target: String, label: String, onBeforeRestart: () -> Unit, onReconnect: () -> Unit) {
        val st = currentState()
        val conn = st.activeConnection ?: return
        if (st.switchingWinSession) return
        scope.launch {
            updateState { it.copy(switchingWinSession = true, winSessionsError = null) }
            client.setTargetWindowsSession(conn, target)
                .onSuccess { restarting ->
                    updateState { it.copy(winSessionTargetMode = target, winSessionSheetOpen = if (restarting) false else it.winSessionSheetOpen) }
                    if (!restarting) {
                        updateState { it.copy(switchingWinSession = false, winSessionSheetOpen = false) }
                        onBanner("Windows session target set ($label)")
                        refreshWindowsSessions(silent = false)
                    } else {
                        onBanner("Switching Windows session to $label...")
                        onBeforeRestart()
                        delay(1100L)
                        updateState { it.copy(switchingWinSession = false) }
                        onReconnect()
                    }
                }
                .onFailure { err ->
                    val msg = err.message ?: "Failed to switch Windows session"
                    updateState { it.copy(switchingWinSession = false, winSessionsError = msg) }
                    onBanner(msg)
                }
        }
    }
}
