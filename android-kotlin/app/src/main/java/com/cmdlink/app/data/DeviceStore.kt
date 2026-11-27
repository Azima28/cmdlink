package com.cmdlink.app.data

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject

class DeviceStore(context: Context) {
    private val prefs = context.getSharedPreferences("cmdlink_prefs", Context.MODE_PRIVATE)

    @Synchronized
    fun loadLaptops(): List<SavedLaptop> {
        val raw = prefs.getString(KEY_LAPTOPS, null)
        if (raw != null) return sortLaptops(parseLaptops(raw))
        if (prefs.getBoolean(KEY_MIGRATED, false)) return emptyList()

        val legacyHost = prefs.getString("host", "")?.trim().orEmpty()
        val legacyPin = prefs.getString("pin", "")?.trim().orEmpty()
        val rawPort = prefs.getInt("port", 9876)
        val legacyPort = if (rawPort == 8765 || rawPort <= 0) 9876 else rawPort
        val legacyName = prefs.getString("host_name", "").orEmpty()
        val legacyAlt = prefs.getString("alt_host", "").orEmpty()
        val legacyIroh = prefs.getString("iroh_node_id", "").orEmpty()
        val legacyRelay = prefs.getString("iroh_relay_url", "").orEmpty()

        prefs.edit().putBoolean(KEY_MIGRATED, true).apply()
        if (legacyPin.length < 4 || (legacyHost.isBlank() && legacyIroh.isBlank())) return emptyList()

        val ts = if (HostUrlHelper.isTailscaleIp(legacyHost)) legacyHost else if (HostUrlHelper.isTailscaleIp(legacyAlt)) legacyAlt else ""
        val lan = if (legacyHost.isNotBlank() && !HostUrlHelper.isTailscaleIp(legacyHost)) legacyHost else if (legacyAlt.isNotBlank() && !HostUrlHelper.isTailscaleIp(legacyAlt)) legacyAlt else ""
        val stableName = legacyName.ifBlank { legacyHost.ifBlank { legacyIroh.take(12) } }
        val migrated = SavedLaptop(
            id = stableName.lowercase() + ":" + legacyPort, name = stableName,
            irohNodeId = legacyIroh, irohRelayUrl = legacyRelay,
            tailscaleIp = ts, lanIp = lan, lastHost = legacyHost, port = legacyPort, pin = legacyPin
        )
        saveLaptops(listOf(migrated))
        return listOf(migrated)
    }

    @Synchronized
    fun upsertLaptop(laptop: SavedLaptop): List<SavedLaptop> {
        val current = loadLaptops()
        val prev = current.find { matchesSameDevice(it, laptop) }
        val merged = if (prev == null) laptop else laptop.copy(
            id = prev.id, alias = laptop.alias.ifBlank { prev.alias },
            groupId = if (laptop.groupId == "default") prev.groupId else laptop.groupId,
            isFavorite = laptop.isFavorite || prev.isFavorite, notes = laptop.notes.ifBlank { prev.notes },
            irohNodeId = laptop.irohNodeId.ifBlank { prev.irohNodeId }, irohRelayUrl = laptop.irohRelayUrl.ifBlank { prev.irohRelayUrl },
            tailscaleIp = laptop.tailscaleIp.ifBlank { prev.tailscaleIp }, lanIp = laptop.lanIp.ifBlank { prev.lanIp },
            lastHost = laptop.lastHost.ifBlank { prev.lastHost }
        )
        val next = sortLaptops(listOf(merged) + current.filterNot { matchesSameDevice(it, merged) })
        saveLaptops(next)
        return next
    }

    @Synchronized
    fun updateLaptopMeta(id: String, alias: String, groupId: String, isFavorite: Boolean, notes: String): List<SavedLaptop> {
        val cleanGroup = groupId.ifBlank { "default" }
        val next = sortLaptops(loadLaptops().map { item ->
            if (item.id.equals(id, ignoreCase = true)) item.copy(alias = alias.trim(), groupId = cleanGroup, isFavorite = isFavorite, notes = notes) else item
        })
        saveLaptops(next)
        return next
    }

    @Synchronized
    fun removeLaptop(id: String): List<SavedLaptop> =
        loadLaptops().filterNot { it.id == id }.also { saveLaptops(it) }

    @Synchronized
    fun loadGroups(): List<DeviceGroup> {
        val raw = prefs.getString(KEY_GROUPS, null)
        val parsed = if (raw != null) try {
            val arr = JSONArray(raw)
            List(arr.length()) { i ->
                val o = arr.getJSONObject(i)
                DeviceGroup(o.optStr("id"), o.optStr("name"), o.optInt("order", i))
            }.filter { it.id.isNotBlank() && it.name.isNotBlank() }
        } catch (_: Exception) { emptyList() } else emptyList()
        val base = parsed.ifEmpty { DEFAULT_GROUPS }
        val withDefault = if (base.any { it.id == "default" }) base else listOf(DEFAULT_GROUPS[0]) + base
        return withDefault.sortedBy { it.order }
    }

    @Synchronized
    fun addGroup(name: String): List<DeviceGroup> {
        val clean = name.trim()
        val current = loadGroups()
        if (clean.isEmpty()) return current
        val baseSlug = clean.lowercase().replace(Regex("[^a-z0-9]+"), "_").trim('_').ifBlank { "group" }
        var id = baseSlug
        var n = 2
        while (current.any { it.id.equals(id, ignoreCase = true) }) { id = "${baseSlug}_$n"; n++ }
        val next = current + DeviceGroup(id = id, name = clean, order = (current.maxOfOrNull { it.order } ?: 0) + 1)
        saveGroups(next)
        return next
    }

    @Synchronized
    fun renameGroup(id: String, name: String): List<DeviceGroup> {
        val clean = name.trim()
        val current = loadGroups()
        if (clean.isEmpty()) return current
        val next = current.map { if (it.id == id) it.copy(name = clean) else it }
        saveGroups(next)
        return next
    }

    @Synchronized
    fun deleteGroup(id: String): List<DeviceGroup> {
        val current = loadGroups()
        if (id == "default") return current
        val nextGroups = current.filterNot { it.id == id }
        saveGroups(nextGroups)
        saveLaptops(loadLaptops().map { if (it.groupId == id) it.copy(groupId = "default") else it })
        return nextGroups
    }

    private fun parseLaptops(raw: String): List<SavedLaptop> = try {
        val arr = JSONArray(raw)
        List(arr.length()) { i ->
            val o = arr.getJSONObject(i)
            SavedLaptop(
                id = o.optStr("id"), name = o.optStr("name"), alias = o.optStr("alias"),
                groupId = o.optStr("group_id", "default").ifBlank { "default" },
                isFavorite = o.optBoolean("favorite", false), notes = o.optStr("notes"),
                irohNodeId = o.optStr("iroh_node_id"), irohRelayUrl = o.optStr("iroh_relay_url"),
                tailscaleIp = o.optStr("ts"), lanIp = o.optStr("lan"), lastHost = o.optStr("last_host"),
                port = o.optInt("port", 9876), pin = o.optStr("pin"), lastUsedMs = o.optLong("last_used", 0L)
            )
        }.filter { it.pin.length >= 4 && (it.irohNodeId.isNotBlank() || it.tailscaleIp.isNotBlank() || it.lanIp.isNotBlank() || it.lastHost.isNotBlank()) }
    } catch (_: Exception) { emptyList() }

    private fun saveLaptops(items: List<SavedLaptop>) {
        val arr = JSONArray()
        items.forEach { item ->
            arr.put(
                JSONObject().put("id", item.id).put("name", item.name).put("alias", item.alias)
                    .put("group_id", item.groupId).put("favorite", item.isFavorite).put("notes", item.notes)
                    .put("iroh_node_id", item.irohNodeId).put("iroh_relay_url", item.irohRelayUrl)
                    .put("ts", item.tailscaleIp).put("lan", item.lanIp).put("last_host", item.lastHost)
                    .put("port", item.port).put("pin", item.pin).put("last_used", item.lastUsedMs)
            )
        }
        prefs.edit().putString(KEY_LAPTOPS, arr.toString()).putBoolean(KEY_MIGRATED, true).apply()
    }

    private fun saveGroups(groups: List<DeviceGroup>) {
        val arr = JSONArray()
        groups.forEach { g -> arr.put(JSONObject().put("id", g.id).put("name", g.name).put("order", g.order)) }
        prefs.edit().putString(KEY_GROUPS, arr.toString()).apply()
    }

    private fun sortLaptops(items: List<SavedLaptop>): List<SavedLaptop> =
        items.sortedWith(compareByDescending<SavedLaptop> { it.isFavorite }.thenByDescending { it.lastUsedMs })

    private fun matchesSameDevice(a: SavedLaptop, b: SavedLaptop): Boolean =
        a.id.equals(b.id, ignoreCase = true) ||
            (b.irohNodeId.isNotBlank() && a.irohNodeId == b.irohNodeId) ||
            (b.tailscaleIp.isNotBlank() && a.tailscaleIp == b.tailscaleIp && a.port == b.port)

    private fun JSONObject.optStr(key: String, def: String = ""): String = if (isNull(key)) def else optString(key, def)

    companion object {
        private const val KEY_LAPTOPS = "saved_laptops_json"
        private const val KEY_GROUPS = "device_groups_json"
        private const val KEY_MIGRATED = "devices_migrated"
        val DEFAULT_GROUPS = listOf(DeviceGroup("default", "General", 0), DeviceGroup("work", "Work", 1), DeviceGroup("personal", "Personal", 2))
    }
}
