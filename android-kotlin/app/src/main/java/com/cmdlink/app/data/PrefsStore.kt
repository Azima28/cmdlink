package com.cmdlink.app.data

import android.content.Context
import org.json.JSONArray

class PrefsStore(context: Context) {
    private val prefs = context.getSharedPreferences("cmdlink_prefs", Context.MODE_PRIVATE)

    fun loadConnection(): HostConnection? {
        val host = prefs.getString("host", "")?.trim().orEmpty()
        val pin = prefs.getString("pin", "")?.trim().orEmpty()
        val rawPort = prefs.getInt("port", 9876)
        val port = if (rawPort == 8765 || rawPort <= 0) 9876 else rawPort
        val name = prefs.getString("host_name", "").orEmpty()
        val alt = prefs.getString("alt_host", "").orEmpty()
        val irohId = prefs.getString("iroh_node_id", "").orEmpty()
        val relay = prefs.getString("iroh_relay_url", "").orEmpty()
        val route = prefs.getString("active_route", "lan").orEmpty().ifBlank { "lan" }
        return if (pin.isNotEmpty() && (host.isNotEmpty() || irohId.isNotEmpty())) {
            HostConnection(
                host = host,
                port = port,
                pin = pin,
                hostName = name,
                altHost = alt,
                irohNodeId = irohId,
                irohRelayUrl = relay,
                activeRoute = route,
                irohLocalPort = 0
            )
        } else {
            null
        }
    }

    fun saveConnection(conn: HostConnection, remotePort: Int = 0) {
        val isLocalIroh = conn.activeRoute == "iroh" && conn.host == "127.0.0.1"
        val persistedHost = if (isLocalIroh) conn.altHost else conn.host
        val persistedPort = when {
            remotePort in 1..65535 -> remotePort
            isLocalIroh -> prefs.getInt("port", 9876).let { if (it == 8765 || it <= 0) 9876 else it }
            else -> conn.port
        }
        prefs.edit()
            .putString("host", persistedHost)
            .putInt("port", persistedPort)
            .putString("pin", conn.pin)
            .putString("host_name", conn.hostName)
            .putString("alt_host", conn.altHost)
            .putString("iroh_node_id", conn.irohNodeId)
            .putString("iroh_relay_url", conn.irohRelayUrl)
            .putString("active_route", conn.activeRoute)
            .apply()
    }

    fun clearActiveConnectionOnly() {
        prefs.edit().remove("pin").apply()
    }

    fun isDarkTheme(): Boolean = prefs.getBoolean("dark_theme", true)
    fun setDarkTheme(dark: Boolean) = prefs.edit().putBoolean("dark_theme", dark).apply()

    fun terminalFontSp(): Float = prefs.getFloat("font_sp", 12.5f).coerceIn(9.5f, 18.0f)
    fun setTerminalFontSp(sp: Float) =
        prefs.edit().putFloat("font_sp", sp.coerceIn(9.5f, 18.0f)).apply()

    fun wordWrap(): Boolean = prefs.getBoolean("word_wrap", true)
    fun setWordWrap(wrap: Boolean) = prefs.edit().putBoolean("word_wrap", wrap).apply()

    fun autoScroll(): Boolean = prefs.getBoolean("auto_scroll", true)
    fun setAutoScroll(enabled: Boolean) = prefs.edit().putBoolean("auto_scroll", enabled).apply()

    fun autoRefresh(): Boolean = prefs.getBoolean("auto_refresh", true)
    fun setAutoRefresh(enabled: Boolean) =
        prefs.edit().putBoolean("auto_refresh", enabled).apply()

    fun preferredLandingTab(): String =
        prefs.getString("preferred_landing_tab", "screen").orEmpty().ifBlank { "screen" }

    fun setPreferredLandingTab(tab: String) =
        prefs.edit().putString("preferred_landing_tab", tab).apply()

    fun autoEnterPreferredMode(): Boolean =
        prefs.getBoolean("auto_enter_preferred_mode", false)

    fun setAutoEnterPreferredMode(enabled: Boolean) =
        prefs.edit().putBoolean("auto_enter_preferred_mode", enabled).apply()

    fun hasSeenRdGestureGuide(): Boolean =
        prefs.getBoolean("has_seen_rd_gesture_guide", false)

    fun setHasSeenRdGestureGuide(seen: Boolean) =
        prefs.edit().putBoolean("has_seen_rd_gesture_guide", seen).apply()

    fun autoSizeVirtualDisplay(): Boolean =
        prefs.getBoolean("auto_size_virtual_display", false)

    fun setAutoSizeVirtualDisplay(enabled: Boolean) =
        prefs.edit().putBoolean("auto_size_virtual_display", enabled).apply()

    fun loadSnippets(): List<String> {
        val raw = prefs.getString("snippets_json", null) ?: return DEFAULT_SNIPPETS
        return try {
            val arr = JSONArray(raw)
            List(arr.length()) { arr.getString(it) }.ifEmpty { DEFAULT_SNIPPETS }
        } catch (_: Exception) {
            DEFAULT_SNIPPETS
        }
    }

    fun saveSnippets(items: List<String>) {
        val arr = JSONArray()
        items.forEach { arr.put(it) }
        prefs.edit().putString("snippets_json", arr.toString()).apply()
    }

    fun addSnippet(current: List<String>, cmd: String): List<String>? {
        val clean = cmd.trim().ifEmpty { return null }
        return (listOf(clean) + current.filterNot { it == clean }).take(30).also { saveSnippets(it) }
    }

    fun removeSnippet(current: List<String>, cmd: String): List<String> =
        current.filterNot { it == cmd }.also { saveSnippets(it) }

    companion object {
        val DEFAULT_SNIPPETS = listOf(
            "dir",
            "ipconfig",
            "git status",
            "tasklist",
            "netstat -ano",
            "cls"
        )
    }
}
