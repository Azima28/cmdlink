package com.cmdlink.app.data

import android.graphics.BitmapFactory
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import org.json.JSONArray
import org.json.JSONObject
import java.net.ConnectException
import java.net.SocketTimeoutException
import java.net.URLEncoder
import java.net.UnknownHostException
import kotlin.coroutines.coroutineContext

data class ScreenPreviewPayload(
    val bitmap: ImageBitmap?,
    val nativeWidth: Int,
    val nativeHeight: Int,
    val monitorCount: Int,
    val hostState: String,
    val detail: String = ""
)

class CmdLinkClient {
    private val jsonMedia = "application/json; charset=utf-8".toMediaType()
    private val http = HttpPool.apiClient
    private val wsHttp = HttpPool.wsClient

    private fun restBuilder(conn: HostConnection, path: String): Request.Builder =
        Request.Builder()
            .url("${conn.baseHttpUrl}$path")
            .header("Authorization", "Bearer ${conn.pin}")
            .header("Connection", "close")

    private suspend fun executeGetWithRetry(req: Request): Pair<Int, String> {
        var lastErr: Exception? = null
        for (attempt in 0 until 2) {
            coroutineContext.ensureActive()
            val call = http.newCall(req)
            val reg = coroutineContext[Job]?.invokeOnCompletion { if (it != null) call.cancel() }
            try {
                call.execute().use { resp ->
                    return resp.code to (resp.body?.string().orEmpty())
                }
            } catch (e: java.io.IOException) {
                coroutineContext.ensureActive()
                lastErr = e
                if (attempt == 0) delay(150)
            } finally {
                reg?.dispose()
            }
        }
        throw lastErr ?: java.io.IOException("Request failed")
    }

    suspend fun verify(conn: HostConnection): Result<VerifyInfo> = withContext(Dispatchers.IO) {
        runCatching {
            val req = restBuilder(conn, "/api/verify").get().build()
            val (code, body) = executeGetWithRetry(req)
            if (code !in 200..299) throw IllegalStateException(parseError(code, body))
            val fallbackPort = if (conn.activeRoute != "iroh" && conn.port in 1..65535) conn.port else 9876
            parseVerifyInfo(JSONObject(body), conn.hostName.ifBlank { conn.host }, fallbackPort)
        }.recoverCatching { err ->
            if (err is CancellationException) throw err
            throw IllegalStateException(formatNetworkError(conn, err))
        }
    }

    suspend fun fetchStatus(conn: HostConnection): Result<VerifyInfo> = withContext(Dispatchers.IO) {
        runCatching {
            val req = restBuilder(conn, "/api/status").get().build()
            val (code, body) = executeGetWithRetry(req)
            if (code !in 200..299) throw IllegalStateException(parseError(code, body))
            val fallbackPort = if (conn.activeRoute != "iroh" && conn.port in 1..65535) conn.port else 9876
            parseVerifyInfo(JSONObject(body), conn.hostName.ifBlank { conn.host }, fallbackPort)
        }.recoverCatching { err ->
            if (err is CancellationException) throw err
            throw IllegalStateException(formatNetworkError(conn, err))
        }
    }

    suspend fun fetchScreenPreview(conn: HostConnection, monitor: Int = 0): Result<ScreenPreviewPayload> =
        withContext(Dispatchers.IO) {
            runCatching {
                val safeMon = monitor.coerceAtLeast(0)
                val req = restBuilder(conn, "/api/rd/preview?monitor=$safeMon").get().build()
                var lastErr: Exception? = null
                var result: ScreenPreviewPayload? = null
                for (attempt in 0 until 3) {
                    coroutineContext.ensureActive()
                    val call = http.newCall(req)
                    val reg = coroutineContext[Job]?.invokeOnCompletion { if (it != null) call.cancel() }
                    try {
                        call.execute().use { resp ->
                            val contentType = resp.header("Content-Type")?.lowercase().orEmpty()
                            val hostStateHeader = resp.header("X-CmdLink-Host-State")?.trim()?.lowercase().orEmpty()
                            val nativeW = resp.header("X-CmdLink-Width")?.trim()?.toIntOrNull()?.coerceAtLeast(0) ?: 0
                            val nativeH = resp.header("X-CmdLink-Height")?.trim()?.toIntOrNull()?.coerceAtLeast(0) ?: 0
                            val monitors = resp.header("X-CmdLink-Monitors")?.trim()?.toIntOrNull()?.coerceAtLeast(1) ?: 1
                            val bytes = resp.body?.bytes() ?: ByteArray(0)
                            if (!resp.isSuccessful) {
                                val errBody = if (bytes.isNotEmpty()) String(bytes, Charsets.UTF_8) else ""
                                throw IllegalStateException(parseError(resp.code, errBody))
                            }
                            result = decodePreviewResponse(bytes, contentType, hostStateHeader, nativeW, nativeH, monitors)
                        }
                        break
                    } catch (e: java.io.IOException) {
                        coroutineContext.ensureActive()
                        lastErr = e
                        if (attempt < 2) delay(220L * (attempt + 1))
                    } finally {
                        reg?.dispose()
                    }
                }
                result ?: throw (lastErr ?: java.io.IOException("Preview request failed"))
            }.recoverCatching { err ->
                if (err is CancellationException) throw err
                throw IllegalStateException(formatNetworkError(conn, err))
            }
        }

    private fun decodePreviewResponse(
        bytes: ByteArray,
        contentType: String,
        hostStateHeader: String,
        nativeW: Int,
        nativeH: Int,
        monitors: Int
    ): ScreenPreviewPayload {
        val looksLikeJson = contentType.contains("application/json") ||
            (bytes.isNotEmpty() && bytes[0] == '{'.code.toByte())
        if (looksLikeJson || bytes.isEmpty() || (hostStateHeader.isNotEmpty() && hostStateHeader != "ok")) {
            var state = hostStateHeader.ifBlank { "ok" }
            var detail = ""
            if (looksLikeJson && bytes.isNotEmpty()) {
                try {
                    val j = JSONObject(String(bytes, Charsets.UTF_8))
                    val jState = j.optStr("host_state").ifBlank { j.optStr("state") }.lowercase()
                    if (jState.isNotBlank()) state = jState
                    detail = j.optStr("detail").ifBlank { j.optStr("message") }
                } catch (_: Exception) {
                }
            }
            if (state == "ok" && bytes.isEmpty()) {
                throw IllegalStateException("Empty preview image from host")
            }
            return ScreenPreviewPayload(
                bitmap = null,
                nativeWidth = nativeW,
                nativeHeight = nativeH,
                monitorCount = monitors,
                hostState = state,
                detail = detail
            )
        }
        val bmp = BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
            ?: throw IllegalStateException("Unsupported preview image format")
        return ScreenPreviewPayload(
            bitmap = bmp.asImageBitmap(),
            nativeWidth = if (nativeW > 0) nativeW else bmp.width,
            nativeHeight = if (nativeH > 0) nativeH else bmp.height,
            monitorCount = monitors,
            hostState = hostStateHeader.ifBlank { "ok" },
            detail = ""
        )
    }

    suspend fun listWindowsSessions(conn: HostConnection): Result<WindowsSessionsResult> = withContext(Dispatchers.IO) {
        runCatching {
            val req = restBuilder(conn, "/api/system/sessions").get().build()
            val (code, body) = executeGetWithRetry(req)
            if (code !in 200..299) throw IllegalStateException(parseError(code, body))
            val j = JSONObject(body)
            val arr = j.optJSONArray("sessions") ?: JSONArray()
            val list = List(arr.length()) { idx ->
                val o = arr.getJSONObject(idx)
                WindowsUserSession(
                    sessionId = o.optInt("session_id", 0), userName = o.optStr("user_name"),
                    domain = o.optStr("domain"), station = o.optStr("station"),
                    state = o.optStr("state", "active"), isRdp = o.optBoolean("is_rdp", false),
                    isCurrent = o.optBoolean("is_current", false), homeDir = o.optStr("home_dir")
                )
            }
            WindowsSessionsResult(
                currentSessionId = j.optInt("current_session_id", 0), currentUser = j.optStr("current_user"),
                currentStation = j.optStr("current_station"), currentState = j.optStr("current_state"),
                isRdp = j.optBoolean("is_rdp", false), targetMode = j.optStr("target_mode", "auto"),
                canSwitch = j.optBoolean("can_switch", false), sessions = list
            )
        }.recoverCatching { err ->
            if (err is CancellationException) throw err
            throw IllegalStateException(formatNetworkError(conn, err))
        }
    }

    suspend fun setTargetWindowsSession(conn: HostConnection, target: String): Result<Boolean> = withContext(Dispatchers.IO) {
        runCatching {
            val bodyJson = JSONObject().put("target", target).toString()
            val req = restBuilder(conn, "/api/system/target-session").post(bodyJson.toRequestBody(jsonMedia)).build()
            val call = http.newCall(req)
            val reg = coroutineContext[Job]?.invokeOnCompletion { if (it != null) call.cancel() }
            try {
                call.execute().use { resp ->
                    val body = resp.body?.string().orEmpty()
                    if (!resp.isSuccessful) throw IllegalStateException(parseError(resp.code, body))
                    JSONObject(body).optBoolean("restarting", true)
                }
            } finally {
                reg?.dispose()
            }
        }.recoverCatching { err ->
            if (err is CancellationException) throw err
            throw IllegalStateException(formatNetworkError(conn, err))
        }
    }

    suspend fun listSessions(
        conn: HostConnection,
        includeHidden: Boolean
    ): Result<Pair<String, List<SessionInfo>>> = withContext(Dispatchers.IO) {
        runCatching {
            val qs = if (includeHidden) "?hidden=1" else ""
            val req = restBuilder(conn, "/api/sessions$qs").get().build()
            val (code, body) = executeGetWithRetry(req)
            if (code !in 200..299) throw IllegalStateException(parseError(code, body))
            val json = JSONObject(body)
            val hostName = json.optStr("host_name", conn.hostName.ifBlank { conn.host })
            val arr = json.optJSONArray("sessions") ?: JSONArray()
            val list = ArrayList<SessionInfo>(arr.length())
            for (i in 0 until arr.length()) list.add(parseSession(arr.getJSONObject(i)))
            hostName to list
        }.recoverCatching { err ->
            if (err is CancellationException) throw err
            throw IllegalStateException(formatNetworkError(conn, err))
        }
    }

    suspend fun createSession(
        conn: HostConnection,
        shell: String,
        mode: String,
        cwd: String?,
        cols: Int,
        rows: Int
    ): Result<SessionInfo> = withContext(Dispatchers.IO) {
        runCatching {
            val payload = JSONObject().apply {
                put("shell", shell)
                put("mode", mode)
                put("cols", cols)
                put("rows", rows)
                if (!cwd.isNullOrBlank()) put("cwd", cwd.trim())
            }
            val req = restBuilder(conn, "/api/sessions")
                .post(payload.toString().toRequestBody(jsonMedia))
                .build()
            val call = http.newCall(req)
            val reg = coroutineContext[Job]?.invokeOnCompletion { if (it != null) call.cancel() }
            try {
                call.execute().use { resp ->
                    val body = resp.body?.string().orEmpty()
                    if (!resp.isSuccessful) throw IllegalStateException(parseError(resp.code, body))
                    parseSession(JSONObject(body).getJSONObject("session"))
                }
            } finally {
                reg?.dispose()
            }
        }.recoverCatching { err ->
            if (err is CancellationException) throw err
            throw IllegalStateException(formatNetworkError(conn, err))
        }
    }

    suspend fun focusSession(conn: HostConnection, sessionId: String): Result<Unit> =
        postAction(conn, "/api/sessions/$sessionId/focus", "{}")

    suspend fun sendSignal(conn: HostConnection, sessionId: String, signal: String): Result<Unit> =
        postAction(conn, "/api/sessions/$sessionId/signal", JSONObject().put("signal", signal).toString())

    suspend fun closeSession(
        conn: HostConnection,
        sessionId: String,
        killExternal: Boolean
    ): Result<Unit> = withContext(Dispatchers.IO) {
        runCatching {
            val qs = if (killExternal) "?kill=1" else ""
            val req = restBuilder(conn, "/api/sessions/$sessionId$qs").delete().build()
            val call = http.newCall(req)
            val reg = coroutineContext[Job]?.invokeOnCompletion { if (it != null) call.cancel() }
            try {
                call.execute().use { resp ->
                    val body = resp.body?.string().orEmpty()
                    if (!resp.isSuccessful) throw IllegalStateException(parseError(resp.code, body))
                }
            } finally {
                reg?.dispose()
            }
        }.onFailure { if (it is CancellationException) throw it }
    }

    private suspend fun postAction(conn: HostConnection, path: String, jsonBody: String): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                val req = restBuilder(conn, path).post(jsonBody.toRequestBody(jsonMedia)).build()
                val call = http.newCall(req)
                val reg = coroutineContext[Job]?.invokeOnCompletion { if (it != null) call.cancel() }
                try {
                    call.execute().use { resp ->
                        val body = resp.body?.string().orEmpty()
                        if (!resp.isSuccessful) throw IllegalStateException(parseError(resp.code, body))
                    }
                } finally {
                    reg?.dispose()
                }
            }.onFailure { if (it is CancellationException) throw it }
        }

    fun openTerminalWebSocket(
        conn: HostConnection,
        sessionId: String,
        onEvent: (WsIncoming) -> Unit
    ): WebSocket {
        val encTok = URLEncoder.encode(conn.pin, "UTF-8").replace("+", "%20")
        val encSess = URLEncoder.encode(sessionId, "UTF-8").replace("+", "%20")
        val req = Request.Builder().url("${conn.baseWsUrl}/ws?token=$encTok&session=$encSess").build()

        return wsHttp.newWebSocket(req, object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                onEvent(WsIncoming.Connected)
            }

            override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
                onMessage(webSocket, bytes.utf8())
            }

            override fun onMessage(webSocket: WebSocket, text: String) {
                try {
                    val json = JSONObject(text)
                    when (json.optString("type")) {
                        "snapshot" -> onEvent(
                            WsIncoming.Snapshot(
                                data = json.optString("data", ""),
                                mode = json.optString("mode", "stream"),
                                title = json.optStr("title"),
                                cols = json.optInt("cols", 80),
                                rows = json.optInt("rows", 24),
                                alive = json.optBoolean("alive", true),
                                historyStartOffset = json.optLong("history_start_offset", 0L).coerceAtLeast(0L),
                                hasMoreHistory = json.optBoolean("has_more_history", false)
                            )
                        )
                        "output" -> onEvent(WsIncoming.Output(json.optString("data", "")))
                        "screen" -> onEvent(
                            WsIncoming.Screen(
                                text = json.optString("text", ""),
                                title = json.optStr("title"),
                                cols = json.optInt("cols", 120),
                                rows = json.optInt("rows", 30),
                                cursorX = json.optInt("cursor_x", 0),
                                cursorY = json.optInt("cursor_y", 0),
                                historyStartOffset = json.optLong("history_start_offset", 0L).coerceAtLeast(0L),
                                hasMoreHistory = json.optBoolean("has_more_history", false)
                            )
                        )
                        "history_chunk" -> onEvent(
                            WsIncoming.HistoryChunk(
                                data = json.optStr("data", ""),
                                startOffset = json.optLong("start_offset", 0L).coerceAtLeast(0L),
                                endOffset = json.optLong("end_offset", 0L).coerceAtLeast(0L),
                                hasMore = json.optBoolean("has_more", false),
                                mode = json.optStr("mode", "stream")
                            )
                        )
                        "exited" -> onEvent(
                            WsIncoming.Exited(if (json.isNull("code")) null else json.optInt("code"))
                        )
                        "error" -> onEvent(WsIncoming.Error(json.optStr("message", "Host error")))
                        "pong" -> onEvent(WsIncoming.Pong)
                    }
                } catch (_: Exception) {
                }
            }

            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                onEvent(WsIncoming.Disconnected(reason.ifBlank { "Connection closed" }))
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                val msg = response?.let { "HTTP ${it.code}: ${it.message}" }
                    ?: (t.localizedMessage ?: "Connection lost")
                onEvent(WsIncoming.Disconnected(msg))
            }
        })
    }

    private fun parseVerifyInfo(json: JSONObject, fallbackHost: String, fallbackPort: Int = 9876): VerifyInfo {
        return VerifyInfo(
            hostName = json.optStr("host_name", fallbackHost).ifBlank { fallbackHost },
            lanIp = json.optStr("lan_ip"),
            tailscaleIp = json.optStr("tailscale_ip"),
            port = json.optInt("port", fallbackPort).takeIf { it in 1..65535 } ?: fallbackPort,
            irohNodeId = json.optStr("iroh_node_id"),
            irohRelayUrl = json.optStr("iroh_relay_url"),
            irohReady = json.optBoolean("iroh_ready", false),
            tailscaleStatus = json.optStr("tailscale_status", "not_installed").ifBlank { "not_installed" },
            tailscaleUnattended = json.optBoolean("tailscale_unattended", false),
            startupMode = json.optStr("startup_mode", "off").ifBlank { "off" },
            version = json.optStr("version"),
            windowsUser = json.optStr("windows_user"),
            sessionId = json.optInt("session_id", 0),
            sessionStation = json.optStr("session_station"),
            sessionState = json.optStr("session_state"),
            isRdp = json.optBoolean("is_rdp", false),
            targetSessionMode = json.optStr("target_session_mode", "auto"),
            canSwitchSession = json.optBoolean("can_switch_session", false)
        )
    }

    private fun parseSession(obj: JSONObject): SessionInfo {
        val procsArr = obj.optJSONArray("processes") ?: JSONArray()
        val procs = List(procsArr.length()) { procsArr.optString(it) }
        return SessionInfo(
            id = obj.optStr("id"),
            kind = obj.optStr("kind", "external"),
            title = obj.optStr("title", "Console"),
            shell = obj.optStr("shell", "cmd"),
            pid = obj.optInt("pid", 0),
            hostType = obj.optStr("host_type", "conhost"),
            visible = obj.optBoolean("visible", true),
            alive = obj.optBoolean("alive", true),
            attached = obj.optBoolean("attached", false),
            exitCode = if (obj.isNull("exit_code")) null else obj.optInt("exit_code"),
            cols = obj.optInt("cols", 100),
            rows = obj.optInt("rows", 30),
            preview = obj.optStr("preview"),
            processes = procs,
            isSelf = obj.optBoolean("is_self", false)
        )
    }

    private fun formatNetworkError(conn: HostConnection, err: Throwable): String {
        if (err is IllegalStateException && !err.message.isNullOrBlank()) return err.message!!
        val target = "${conn.host}:${conn.port}"
        return when (err) {
            is SocketTimeoutException -> {
                if (conn.activeRoute == "iroh") {
                    "Timed out verifying Iroh P2P tunnel to ${conn.hostName.ifBlank { "laptop" }}."
                } else if (HostUrlHelper.isTailscaleIp(conn.host)) {
                    "Timed out reaching $target. Make sure Tailscale VPN is ON on both phone and laptop, and cmdlink.exe is running."
                } else {
                    "Timed out reaching $target. Check same Wi-Fi, Windows Firewall, or use Iroh / Tailscale."
                }
            }
            is ConnectException -> "Connection refused at $target. Make sure cmdlink.exe is running on port ${conn.port}."
            is UnknownHostException -> "Cannot resolve host \"${conn.host}\". Check the IP address or DNS."
            else -> err.localizedMessage ?: "Failed to reach $target"
        }
    }

    private fun parseError(code: Int, body: String): String {
        try {
            val msg = JSONObject(body).optStr("error")
            if (msg.isNotBlank()) return msg
        } catch (_: Exception) {
        }
        return when (code) {
            401 -> "Invalid PIN. Check the PIN shown on CmdLink Host."
            403 -> "Screen access is disabled by host policy."
            429 -> "Too many invalid PIN attempts. Wait 60 seconds."
            404 -> "Session no longer exists on host."
            else -> "Host returned HTTP $code"
        }
    }

    private fun JSONObject.optStr(key: String, def: String = ""): String =
        if (isNull(key)) def else optString(key, def)
}
