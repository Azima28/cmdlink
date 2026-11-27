package com.cmdlink.app.ui

import android.content.Context
import com.cmdlink.app.data.DeviceGroup
import com.cmdlink.app.data.DeviceRuntimeStatus
import com.cmdlink.app.data.DeviceStore
import com.cmdlink.app.data.FleetProber
import com.cmdlink.app.data.HostConnection
import com.cmdlink.app.data.HostUrlHelper
import com.cmdlink.app.data.ParsedPairLink
import com.cmdlink.app.data.ProbeStatus
import com.cmdlink.app.data.SavedLaptop
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class FleetController(
    context: Context,
    private val scope: CoroutineScope,
    private val currentState: () -> AppUiState,
    private val updateState: ((AppUiState) -> AppUiState) -> Unit,
    private val onBanner: (String) -> Unit
) {
    private val store = DeviceStore(context)
    private val prober = FleetProber()
    private var probeJob: Job? = null
    private val liveStatuses = LinkedHashMap<String, DeviceRuntimeStatus>()
    @Volatile
    private var lastTsActive = false

    fun loadLaptops(): List<SavedLaptop> = store.loadLaptops()
    fun loadGroups(): List<DeviceGroup> = store.loadGroups()
    fun isLocalTailscaleActive(): Boolean = prober.isLocalTailscaleActive()

    fun upsertDevice(laptop: SavedLaptop): List<SavedLaptop> = store.upsertLaptop(laptop)

    fun selectGroupFilter(groupId: String) = updateState { it.copy(selectedGroupId = groupId) }
    fun updateDeviceSearch(query: String) = updateState { it.copy(deviceSearchQuery = query) }
    fun probeCurrentFleet() = probeFleet(currentState().savedLaptops)

    fun updateDeviceMeta(
        id: String,
        alias: String,
        groupId: String,
        isFavorite: Boolean,
        notes: String
    ) {
        val next = store.updateLaptopMeta(id, alias, groupId, isFavorite, notes)
        updateState { it.copy(savedLaptops = next) }
        onBanner("Saved device details")
    }

    fun toggleFavorite(laptop: SavedLaptop) {
        val next = store.updateLaptopMeta(laptop.id, laptop.alias, laptop.groupId, !laptop.isFavorite, laptop.notes)
        updateState { it.copy(savedLaptops = next) }
    }

    fun removeDevice(id: String) {
        synchronized(liveStatuses) { liveStatuses.remove(id) }
        val next = store.removeLaptop(id)
        updateState { it.copy(savedLaptops = next) }
        onBanner("Removed device")
    }

    fun addGroup(name: String) {
        val next = store.addGroup(name)
        updateState { it.copy(deviceGroups = next) }
        onBanner("Added group ${name.trim()}")
    }

    fun renameGroup(id: String, name: String) {
        val next = store.renameGroup(id, name)
        updateState { it.copy(deviceGroups = next) }
    }

    fun deleteGroup(id: String) {
        val groups = store.deleteGroup(id)
        val devices = store.loadLaptops()
        updateState {
            it.copy(
                deviceGroups = groups,
                savedLaptops = devices,
                selectedGroupId = if (it.selectedGroupId == id) "all" else it.selectedGroupId
            )
        }
    }

    fun probeFleet(devices: List<SavedLaptop>) {
        probeJob?.cancel()
        val tsActive = prober.isLocalTailscaleActive()
        lastTsActive = tsActive
        if (devices.isEmpty()) {
            val snap = synchronized(liveStatuses) {
                liveStatuses.clear()
                emptyMap<String, DeviceRuntimeStatus>()
            }
            publishStatuses(snap, false, tsActive)
            return
        }

        val validIds = devices.mapTo(HashSet(devices.size)) { it.id }
        val initialSnap = synchronized(liveStatuses) {
            liveStatuses.keys.retainAll(validIds)
            val now = System.currentTimeMillis()
            devices.forEach { d ->
                val prev = liveStatuses[d.id]
                liveStatuses[d.id] = DeviceRuntimeStatus(
                    status = ProbeStatus.CHECKING,
                    routeLabel = prev?.routeLabel.orEmpty(),
                    latencyMs = prev?.latencyMs ?: -1L,
                    tailscaleStatus = prev?.tailscaleStatus.orEmpty(),
                    checkedAtMs = now
                )
            }
            liveStatuses.toMap()
        }
        publishStatuses(initialSnap, true, tsActive)

        probeJob = scope.launch(Dispatchers.Main.immediate) {
            prober.probeFleetProgressive(devices) { id, status ->
                val snap = synchronized(liveStatuses) {
                    liveStatuses[id] = status
                    liveStatuses.toMap()
                }
                withContext(Dispatchers.Main.immediate) {
                    publishStatuses(snap, true, tsActive)
                }
            }
            val finalSnap = synchronized(liveStatuses) { liveStatuses.toMap() }
            publishStatuses(finalSnap, false, tsActive)
        }
    }

    private fun publishStatuses(
        statuses: Map<String, DeviceRuntimeStatus>,
        probing: Boolean,
        tsActive: Boolean
    ) {
        updateState { it.copy(deviceStatuses = statuses, probingFleet = probing, localTailscaleActive = tsActive) }
    }

    fun findMatchingLaptop(conn: HostConnection, devices: List<SavedLaptop>): SavedLaptop? =
        devices.find { d ->
            (conn.irohNodeId.isNotBlank() && d.irohNodeId == conn.irohNodeId) ||
                (conn.hostName.isNotBlank() && d.name.equals(conn.hostName, ignoreCase = true)) ||
                (conn.host.isNotBlank() && (d.lanIp == conn.host || d.tailscaleIp == conn.host || d.lastHost == conn.host))
        }

    fun candidatesForLaptop(laptop: SavedLaptop): List<HostConnection> {
        val out = ArrayList<HostConnection>(4)
        val name = laptop.displayName
        val irohId = laptop.irohNodeId
        val relay = laptop.irohRelayUrl
        if (laptop.lanIp.isNotBlank()) {
            out.add(HostConnection(laptop.lanIp, laptop.port, laptop.pin, name, laptop.tailscaleIp, irohId, relay, "lan", 0))
        }
        if (laptop.tailscaleIp.isNotBlank()) {
            out.add(HostConnection(laptop.tailscaleIp, laptop.port, laptop.pin, name, laptop.lanIp, irohId, relay, "tailscale", 0))
        }
        if (laptop.lastHost.isNotBlank() &&
            laptop.lastHost != laptop.lanIp &&
            laptop.lastHost != laptop.tailscaleIp &&
            laptop.lastHost != "127.0.0.1"
        ) {
            val route = if (HostUrlHelper.isTailscaleIp(laptop.lastHost)) "tailscale" else "lan"
            val alt = laptop.lanIp.ifBlank { laptop.tailscaleIp }
            out.add(HostConnection(laptop.lastHost, laptop.port, laptop.pin, name, alt, irohId, relay, route, 0))
        }
        if (out.isEmpty() && irohId.isNotBlank()) {
            out.add(HostConnection("", laptop.port, laptop.pin, name, "", irohId, relay, "iroh", 0))
        }
        return out
    }

    fun candidatesForPairLink(parsed: ParsedPairLink): List<HostConnection> {
        val out = ArrayList<HostConnection>(3)
        if (parsed.lanIp.isNotBlank()) {
            out.add(
                HostConnection(
                    host = parsed.lanIp,
                    port = parsed.port,
                    pin = parsed.pin,
                    hostName = parsed.name,
                    altHost = parsed.tailscaleIp,
                    irohNodeId = parsed.irohNodeId,
                    irohRelayUrl = parsed.irohRelayUrl,
                    activeRoute = "lan"
                )
            )
        }
        if (parsed.tailscaleIp.isNotBlank()) {
            out.add(
                HostConnection(
                    host = parsed.tailscaleIp,
                    port = parsed.port,
                    pin = parsed.pin,
                    hostName = parsed.name,
                    altHost = parsed.lanIp,
                    irohNodeId = parsed.irohNodeId,
                    irohRelayUrl = parsed.irohRelayUrl,
                    activeRoute = "tailscale"
                )
            )
        }
        if (out.isEmpty() && parsed.irohNodeId.isNotBlank()) {
            out.add(
                HostConnection(
                    host = "",
                    port = parsed.port,
                    pin = parsed.pin,
                    hostName = parsed.name,
                    irohNodeId = parsed.irohNodeId,
                    irohRelayUrl = parsed.irohRelayUrl,
                    activeRoute = "iroh"
                )
            )
        }
        return out
    }

    fun candidatesForSavedConnection(saved: HostConnection, matching: SavedLaptop?): List<HostConnection> {
        if (matching != null) return candidatesForLaptop(matching)
        val out = ArrayList<HostConnection>(3)
        if (saved.host.isNotBlank() && saved.host != "127.0.0.1") {
            out.add(saved.copy(irohLocalPort = 0))
        }
        if (saved.altHost.isNotBlank() && saved.altHost != saved.host && saved.altHost != "127.0.0.1") {
            val route = if (HostUrlHelper.isTailscaleIp(saved.altHost)) "tailscale" else "lan"
            out.add(saved.copy(host = saved.altHost, altHost = saved.host, activeRoute = route, irohLocalPort = 0))
        }
        if (out.isEmpty() && saved.irohNodeId.isNotBlank()) {
            out.add(saved.copy(host = "", activeRoute = "iroh", irohLocalPort = 0))
        }
        return out
    }

    fun filterDevices(
        devices: List<SavedLaptop>,
        selectedGroupId: String,
        searchQuery: String
    ): List<SavedLaptop> {
        val q = searchQuery.trim()
        return devices.filter { d ->
            val groupOk = when (selectedGroupId) {
                "all" -> true
                "favorites" -> d.isFavorite
                else -> d.groupId == selectedGroupId
            }
            val queryOk = q.isEmpty() ||
                d.displayName.contains(q, ignoreCase = true) ||
                d.name.contains(q, ignoreCase = true) ||
                d.notes.contains(q, ignoreCase = true) ||
                d.lanIp.contains(q, ignoreCase = true) ||
                d.tailscaleIp.contains(q, ignoreCase = true) ||
                d.lastHost.contains(q, ignoreCase = true) ||
                d.irohNodeId.contains(q, ignoreCase = true)
            groupOk && queryOk
        }
    }

    fun cancelProbe() {
        val hadJob = probeJob != null
        probeJob?.cancel()
        probeJob = null
        if (hadJob) {
            val snap = synchronized(liveStatuses) { liveStatuses.toMap() }
            publishStatuses(snap, false, lastTsActive)
        }
    }
}
