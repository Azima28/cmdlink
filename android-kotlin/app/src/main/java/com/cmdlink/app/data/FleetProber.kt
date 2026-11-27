package com.cmdlink.app.data

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext
import okhttp3.Request
import org.json.JSONObject
import java.net.Inet4Address
import java.net.NetworkInterface
import java.util.concurrent.atomic.AtomicInteger

class FleetProber {
    private val probeHttp = HttpPool.probeClient
    private val probeScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    fun localTailscaleIp(): String? = try {
        val interfaces = NetworkInterface.getNetworkInterfaces()
        var found: String? = null
        while (interfaces != null && interfaces.hasMoreElements() && found == null) {
            val nif = interfaces.nextElement()
            if (!nif.isUp || nif.isLoopback) continue
            val addrs = nif.inetAddresses
            while (addrs.hasMoreElements()) {
                val addr = addrs.nextElement()
                if (addr is Inet4Address) {
                    val b = addr.address
                    if (b.size == 4 && (b[0].toInt() and 0xFF) == 100 && (b[1].toInt() and 0xFF) in 64..127) {
                        found = addr.hostAddress
                        break
                    }
                }
            }
        }
        found
    } catch (_: Exception) { null }

    fun isLocalTailscaleActive(): Boolean = localTailscaleIp() != null

    suspend fun probeFleet(devices: List<SavedLaptop>): Map<String, DeviceRuntimeStatus> =
        probeFleetProgressive(devices) { _, _ -> }

    suspend fun probeFleetProgressive(
        devices: List<SavedLaptop>,
        onDeviceStatus: suspend (String, DeviceRuntimeStatus) -> Unit
    ): Map<String, DeviceRuntimeStatus> = coroutineScope {
        if (devices.isEmpty()) return@coroutineScope emptyMap()
        val gate = Semaphore(8)
        devices.map { device ->
            async(Dispatchers.IO) {
                gate.withPermit {
                    val status = probeDevice(device)
                    coroutineContext.ensureActive()
                    onDeviceStatus(device.id, status)
                    device.id to status
                }
            }
        }.awaitAll().toMap()
    }

    suspend fun probeDevice(device: SavedLaptop): DeviceRuntimeStatus {
        val lanHost = device.lanIp.ifBlank {
            if (device.lastHost.isNotBlank() && !HostUrlHelper.isTailscaleIp(device.lastHost) && device.lastHost != "127.0.0.1") {
                device.lastHost
            } else {
                ""
            }
        }
        val tsHost = device.tailscaleIp.ifBlank {
            if (HostUrlHelper.isTailscaleIp(device.lastHost)) device.lastHost else ""
        }
        val hasFastHttpRoute = lanHost.isNotBlank() || tsHost.isNotBlank()

        val tasks = ArrayList<suspend () -> DeviceRuntimeStatus?>(3)
        if (device.irohNodeId.isNotBlank() && IrohBridge.isAvailable) {
            tasks.add {
                if (hasFastHttpRoute) delay(150)
                probeIroh(device.irohNodeId, device.irohRelayUrl)
            }
        }
        if (lanHost.isNotBlank()) {
            tasks.add { probeHttpHealth(lanHost, device.port, ProbeStatus.ONLINE_LAN, "LAN $lanHost", device.irohNodeId) }
        }
        if (tsHost.isNotBlank()) {
            tasks.add { probeHttpHealth(tsHost, device.port, ProbeStatus.ONLINE_TAILSCALE, "Tailscale $tsHost", device.irohNodeId) }
        }
        if (tasks.isEmpty()) {
            return DeviceRuntimeStatus(ProbeStatus.OFFLINE, "No route", -1L, "", System.currentTimeMillis())
        }

        val winner = CompletableDeferred<DeviceRuntimeStatus>()
        val remaining = AtomicInteger(tasks.size)
        val raceJob = Job()
        val jobs = tasks.map { task ->
            probeScope.launch(raceJob) {
                val res = try {
                    task()
                } catch (ce: CancellationException) {
                    if (remaining.decrementAndGet() == 0) {
                        winner.complete(DeviceRuntimeStatus(ProbeStatus.OFFLINE, "Offline", -1L, "", System.currentTimeMillis()))
                    }
                    throw ce
                } catch (_: Exception) {
                    null
                }
                if (res != null && res.status.isOnline) {
                    winner.complete(res)
                } else if (remaining.decrementAndGet() == 0) {
                    winner.complete(DeviceRuntimeStatus(ProbeStatus.OFFLINE, "Offline", -1L, "", System.currentTimeMillis()))
                }
            }
        }
        return try {
            winner.await()
        } finally {
            jobs.forEach { it.cancel() }
            raceJob.cancel()
        }
    }

    private suspend fun probeIroh(nodeId: String, relayUrl: String): DeviceRuntimeStatus? = withContext(Dispatchers.IO) {
        coroutineContext.ensureActive()
        val ms = IrohBridge.probePeer(nodeId, relayUrl)
        if (ms >= 0L) {
            val pathInfo = IrohBridge.getPathInfo(nodeId)
            val status = when {
                pathInfo?.isDirect == true -> ProbeStatus.ONLINE_IROH_DIRECT
                pathInfo?.isRelay == true -> ProbeStatus.ONLINE_IROH_RELAY
                else -> ProbeStatus.ONLINE_IROH
            }
            val label = when {
                pathInfo?.isLan == true -> "Direct LAN"
                status == ProbeStatus.ONLINE_IROH_DIRECT -> "Direct P2P"
                status == ProbeStatus.ONLINE_IROH_RELAY -> "Relay"
                else -> "Iroh P2P"
            }
            val rtt = if (pathInfo != null && pathInfo.rttMs > 0L) pathInfo.rttMs else ms
            DeviceRuntimeStatus(
                status = status,
                routeLabel = label,
                latencyMs = rtt,
                tailscaleStatus = "",
                irohPathKind = pathInfo?.kind.orEmpty(),
                checkedAtMs = System.currentTimeMillis()
            )
        } else null
    }

    private suspend fun probeHttpHealth(
        host: String,
        port: Int,
        onlineStatus: ProbeStatus,
        routeLabel: String,
        expectedIrohNodeId: String
    ): DeviceRuntimeStatus? = withContext(Dispatchers.IO) {
        coroutineContext.ensureActive()
        val start = System.currentTimeMillis()
        val req = Request.Builder().url("http://$host:$port/api/health").header("Connection", "close").get().build()
        val call = probeHttp.newCall(req)
        val reg = coroutineContext[Job]?.invokeOnCompletion { if (it != null) call.cancel() }
        try {
            call.execute().use { resp ->
                if (!resp.isSuccessful) return@withContext null
                val body = resp.body?.string().orEmpty()
                val latency = (System.currentTimeMillis() - start).coerceAtLeast(1L)
                val j = try {
                    JSONObject(body)
                } catch (_: Exception) {
                    return@withContext null
                }
                if (!j.optBoolean("ok", false)) return@withContext null
                val svc = if (j.isNull("service")) "" else j.optString("service", "")
                if (!svc.equals("cmdlink", ignoreCase = true)) return@withContext null
                val respNodeId = if (j.isNull("iroh_node_id")) "" else j.optString("iroh_node_id", "").trim()
                if (expectedIrohNodeId.isNotBlank() && respNodeId.isNotBlank() && respNodeId != expectedIrohNodeId.trim()) {
                    return@withContext null
                }
                val tsStatus = if (j.isNull("tailscale_status")) "" else j.optString("tailscale_status", "")
                DeviceRuntimeStatus(onlineStatus, routeLabel, latency, tsStatus, System.currentTimeMillis())
            }
        } catch (ce: CancellationException) {
            throw ce
        } catch (_: Exception) {
            null
        } finally {
            reg?.dispose()
        }
    }
}
