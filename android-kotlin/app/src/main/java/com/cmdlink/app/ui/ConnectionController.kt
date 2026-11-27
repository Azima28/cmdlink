package com.cmdlink.app.ui

import com.cmdlink.app.data.CmdLinkClient
import com.cmdlink.app.data.DiscoveredHost
import com.cmdlink.app.data.HostConnection
import com.cmdlink.app.data.HostUrlHelper
import com.cmdlink.app.data.IrohBridge
import com.cmdlink.app.data.LanDiscovery
import com.cmdlink.app.data.VerifyInfo
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference

sealed class SmartConnectResult {
    data class Connected(val connection: HostConnection, val verify: VerifyInfo, val note: String? = null) : SmartConnectResult()
    data class Failed(val error: String, val discoveredHosts: List<DiscoveredHost>) : SmartConnectResult()
}

/**
 * Priority route controller:
 * 1) Strict primary: Iroh P2P E2EE (TLS 1.3 + mDNS/relay) when irohNodeId is present
 * 2) Clean fallback: Wi-Fi LAN, then Tailscale VPN
 * 3) Strict UDP LAN discovery auto-heal only for matching pinned irohNodeId
 */
class ConnectionController(private val client: CmdLinkClient) {
    private val activeIrohPort = AtomicInteger(0)
    private val raceScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val currentRaceJob = AtomicReference<Job?>(null)

    fun disconnect() {
        currentRaceJob.getAndSet(null)?.cancel()
        val oldPort = activeIrohPort.getAndSet(0)
        if (oldPort > 0) IrohBridge.stopTunnel(oldPort)
    }

    suspend fun connectSmart(candidates: List<HostConnection>, expectedName: String = ""): SmartConnectResult {
        disconnect()
        val valid = candidates.filter { (it.host.isNotBlank() || it.irohNodeId.isNotBlank()) && it.pin.length >= 4 }
        if (valid.isEmpty()) {
            return SmartConnectResult.Failed("No valid laptop address, Iroh Node ID, or PIN provided.", emptyList())
        }

        val pin = valid.first().pin
        val remotePort = valid.firstOrNull { it.port > 0 && it.host != "127.0.0.1" }?.port ?: 9876
        val irohNodeId = valid.firstNotNullOfOrNull { it.irohNodeId.takeIf(String::isNotBlank) }.orEmpty()
        val irohRelayUrl = valid.firstNotNullOfOrNull { it.irohRelayUrl.takeIf(String::isNotBlank) }.orEmpty()
        val lanList = valid.filter { it.host.isNotBlank() && !HostUrlHelper.isTailscaleIp(it.host) && it.host != "127.0.0.1" }
            .distinctBy { "${it.host}:${it.port}" }.map { it.copy(activeRoute = "lan", irohLocalPort = 0) }
        val tsList = valid.filter { it.host.isNotBlank() && HostUrlHelper.isTailscaleIp(it.host) }
            .distinctBy { "${it.host}:${it.port}" }.map { it.copy(activeRoute = "tailscale", irohLocalPort = 0) }

        var lastErr: String? = null
        val altForIroh = lanList.firstOrNull()?.host.orEmpty().ifBlank { tsList.firstOrNull()?.host.orEmpty() }

        if (irohNodeId.isNotBlank() && IrohBridge.isAvailable) {
            val (irohWinner, irohErr) = tryConnectIroh(irohNodeId, irohRelayUrl, pin, expectedName, altForIroh)
            if (irohWinner != null) {
                val (winner, info) = irohWinner
                return SmartConnectResult.Connected(HostUrlHelper.enrichWithVerify(winner, info), info)
            }
            if (isPinRejected(irohErr)) return SmartConnectResult.Failed(irohErr!!, emptyList())
            if (!irohErr.isNullOrBlank()) lastErr = irohErr
        }

        if (lanList.isNotEmpty()) {
            val (lanWinner, lanErr) = raceVerifyList(lanList)
            if (lanWinner != null) {
                val (winner, info) = lanWinner
                return SmartConnectResult.Connected(HostUrlHelper.enrichWithVerify(winner, info), info)
            }
            if (isPinRejected(lanErr)) return SmartConnectResult.Failed(lanErr!!, emptyList())
            if (!lanErr.isNullOrBlank() && lastErr == null) lastErr = lanErr
        }

        if (tsList.isNotEmpty()) {
            val (tsWinner, tsErr) = raceVerifyList(tsList)
            if (tsWinner != null) {
                val (winner, info) = tsWinner
                return SmartConnectResult.Connected(HostUrlHelper.enrichWithVerify(winner, info), info)
            }
            if (isPinRejected(tsErr)) return SmartConnectResult.Failed(tsErr!!, emptyList())
            if (!tsErr.isNullOrBlank()) lastErr = tsErr
        }

        val hosts = LanDiscovery.scanWifi(timeoutMs = 1400)
        val matched = if (irohNodeId.isNotBlank()) hosts.find { it.irohNodeId == irohNodeId } else null
        if (matched != null) {
            val healRelay = matched.irohRelayUrl.ifBlank { irohRelayUrl }
            if (matched.irohRelayUrl.isNotBlank() && matched.irohRelayUrl != irohRelayUrl && IrohBridge.isAvailable) {
                val alt = matched.ip.ifBlank { matched.tailscaleIp }
                val (irohHealed, irohHealErr) = tryConnectIroh(irohNodeId, healRelay, pin, matched.name, alt)
                if (irohHealed != null) {
                    val (winner, info) = irohHealed
                    val enriched = HostUrlHelper.enrichWithVerify(winner, info)
                    return SmartConnectResult.Connected(enriched, info, "Auto-connected to ${enriched.hostName} (Iroh E2EE)")
                }
                if (isPinRejected(irohHealErr)) return SmartConnectResult.Failed(irohHealErr!!, emptyList())
            }

            val healLan = if (matched.ip.isNotBlank() && lanList.none { it.host == matched.ip && it.port == matched.port }) {
                listOf(HostConnection(matched.ip, matched.port, pin, matched.name, matched.tailscaleIp, irohNodeId, healRelay, "lan", 0))
            } else emptyList()
            if (healLan.isNotEmpty()) {
                val (lanHealed, lanHealErr) = raceVerifyList(healLan)
                if (lanHealed != null) {
                    val (winner, info) = lanHealed
                    val enriched = HostUrlHelper.enrichWithVerify(winner, info)
                    return SmartConnectResult.Connected(enriched, info, "Auto-connected to ${enriched.hostName} (${enriched.host})")
                }
                if (isPinRejected(lanHealErr)) return SmartConnectResult.Failed(lanHealErr!!, emptyList())
            }

            val healTs = if (matched.tailscaleIp.isNotBlank() && tsList.none { it.host == matched.tailscaleIp && it.port == matched.port }) {
                listOf(HostConnection(matched.tailscaleIp, matched.port, pin, matched.name, matched.ip, irohNodeId, healRelay, "tailscale", 0))
            } else emptyList()
            if (healTs.isNotEmpty()) {
                val (tsHealed, tsHealErr) = raceVerifyList(healTs)
                if (tsHealed != null) {
                    val (winner, info) = tsHealed
                    val enriched = HostUrlHelper.enrichWithVerify(winner, info)
                    return SmartConnectResult.Connected(enriched, info, "Auto-connected to ${enriched.hostName} (${enriched.host})")
                }
                if (isPinRejected(tsHealErr)) return SmartConnectResult.Failed(tsHealErr!!, emptyList())
            }
        }

        val tried = (lanList + tsList).joinToString(" or ") { "${it.host}:$remotePort" }
            .ifBlank { if (irohNodeId.isNotBlank()) "Iroh peer ${irohNodeId.take(10)}" else "laptop" }
        return SmartConnectResult.Failed(lastErr ?: "Could not reach $tried. Make sure cmdlink.exe is running.", hosts)
    }

    private suspend fun tryConnectIroh(
        irohNodeId: String,
        irohRelayUrl: String,
        pin: String,
        expectedName: String,
        altHost: String
    ): Pair<Pair<HostConnection, VerifyInfo>?, String?> {
        val result = CompletableDeferred<Pair<Pair<HostConnection, VerifyInfo>?, String?>>()
        val cancelled = AtomicBoolean(false)
        val job = raceScope.launch {
            try {
                val localPort = IrohBridge.startTunnel(irohNodeId, irohRelayUrl, pin)
                if (localPort > 0) {
                    if (cancelled.get() || !isActive) {
                        IrohBridge.stopTunnel(localPort)
                        result.complete(null to null)
                        return@launch
                    }
                    val irohConn = HostConnection(
                        host = "127.0.0.1",
                        port = localPort,
                        pin = pin,
                        hostName = expectedName,
                        altHost = altHost,
                        irohNodeId = irohNodeId,
                        irohRelayUrl = irohRelayUrl,
                        activeRoute = "iroh",
                        irohLocalPort = localPort
                    )
                    val res = client.verify(irohConn)
                    if (res.isSuccess) {
                        val info = res.getOrThrow()
                        val claimed = synchronized(activeIrohPort) {
                            if (cancelled.get() || !isActive) false
                            else {
                                activeIrohPort.set(localPort)
                                true
                            }
                        }
                        if (claimed) result.complete((irohConn to info) to null)
                        else {
                            IrohBridge.stopTunnel(localPort)
                            result.complete(null to null)
                        }
                    } else {
                        IrohBridge.stopTunnel(localPort)
                        result.complete(null to res.exceptionOrNull()?.message)
                    }
                } else {
                    result.complete(null to IrohBridge.lastError())
                }
            } catch (ce: CancellationException) {
                result.complete(null to null)
                throw ce
            } catch (t: Throwable) {
                result.complete(null to t.message)
            }
        }
        currentRaceJob.getAndSet(job)?.cancel()
        return try {
            result.await()
        } finally {
            cancelled.set(true)
            job.cancel()
            currentRaceJob.compareAndSet(job, null)
        }
    }

    private suspend fun raceVerifyList(candidates: List<HostConnection>): Pair<Pair<HostConnection, VerifyInfo>?, String?> {
        if (candidates.isEmpty()) return null to null
        val winner = CompletableDeferred<Pair<HostConnection, VerifyInfo>?>()
        val firstErr = AtomicReference<String?>(null)
        val remaining = AtomicInteger(candidates.size)
        val raceJob = Job()
        currentRaceJob.getAndSet(raceJob)?.cancel()
        val jobs = candidates.map { candidate ->
            raceScope.launch(raceJob) {
                try {
                    val res = client.verify(candidate)
                    if (res.isSuccess) {
                        winner.complete(candidate to res.getOrThrow())
                    } else {
                        recordErr(firstErr, res.exceptionOrNull()?.message)
                        if (remaining.decrementAndGet() == 0) winner.complete(null)
                    }
                } catch (ce: CancellationException) {
                    if (remaining.decrementAndGet() == 0) winner.complete(null)
                    throw ce
                } catch (t: Throwable) {
                    recordErr(firstErr, t.message)
                    if (remaining.decrementAndGet() == 0) winner.complete(null)
                }
            }
        }
        return try {
            val result = winner.await()
            result to firstErr.get()
        } finally {
            jobs.forEach { it.cancel() }
            raceJob.cancel()
            currentRaceJob.compareAndSet(raceJob, null)
        }
    }

    private fun recordErr(ref: AtomicReference<String?>, msg: String?) {
        if (msg.isNullOrBlank()) return
        ref.compareAndSet(null, msg)
        if (isPinRejected(msg)) ref.set(msg)
    }

    private fun isPinRejected(err: String?): Boolean =
        err != null && (err.contains("PIN", ignoreCase = true) || err.contains("429") || err.contains("401"))
}
