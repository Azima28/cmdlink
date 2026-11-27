package com.cmdlink.app.data

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.NetworkInterface
import java.net.SocketTimeoutException

object LanDiscovery {
    private const val DISCOVERY_PORT = 9877
    private val PROBE_BYTES = "CMDLINK_DISCOVER".toByteArray(Charsets.UTF_8)

    suspend fun scanWifi(timeoutMs: Int = 1400): List<DiscoveredHost> = withContext(Dispatchers.IO) {
        val found = LinkedHashMap<String, DiscoveredHost>()
        var socket: DatagramSocket? = null
        try {
            socket = DatagramSocket().apply {
                broadcast = true
                soTimeout = 350
            }

            // Broadcast to 255.255.255.255 and every active IPv4 interface broadcast address
            val targets = LinkedHashSet<InetAddress>()
            targets.add(InetAddress.getByName("255.255.255.255"))
            try {
                val interfaces = NetworkInterface.getNetworkInterfaces()
                while (interfaces != null && interfaces.hasMoreElements()) {
                    val nif = interfaces.nextElement()
                    if (!nif.isUp || nif.isLoopback) continue
                    for (ifaceAddr in nif.interfaceAddresses) {
                        ifaceAddr.broadcast?.let { targets.add(it) }
                    }
                }
            } catch (_: Exception) {
            }

            for (addr in targets) {
                try {
                    val pkt = DatagramPacket(PROBE_BYTES, PROBE_BYTES.size, addr, DISCOVERY_PORT)
                    socket.send(pkt)
                } catch (_: Exception) {
                }
            }

            val buf = ByteArray(1024)
            val deadline = System.currentTimeMillis() + timeoutMs
            while (System.currentTimeMillis() < deadline) {
                try {
                    val reply = DatagramPacket(buf, buf.size)
                    socket.receive(reply)
                    val text = String(reply.data, 0, reply.length, Charsets.UTF_8)
                    val json = JSONObject(text)
                    if (json.optString("service") == "cmdlink") {
                        val ip = json.optString("ip").ifBlank { reply.address.hostAddress.orEmpty() }
                        val tsIp = json.optString("tailscale_ip", "").trim()
                        val port = json.optInt("port", 9876)
                        val name = json.optString("name", ip)
                        val version = json.optString("version", "0.1.0")
                        val irohNodeId = json.optString("iroh_node_id", "").trim()
                        val irohRelayUrl = json.optString("iroh_relay_url", "").trim()
                        if (ip.isNotBlank() || irohNodeId.isNotBlank()) {
                            found["$ip:$port:$irohNodeId"] = DiscoveredHost(
                                name = name,
                                ip = ip,
                                tailscaleIp = tsIp,
                                port = port,
                                version = version,
                                irohNodeId = irohNodeId,
                                irohRelayUrl = irohRelayUrl
                            )
                        }
                    }
                } catch (_: SocketTimeoutException) {
                    // Continue until deadline
                } catch (_: Exception) {
                }
            }
        } catch (_: Exception) {
        } finally {
            try {
                socket?.close()
            } catch (_: Exception) {
            }
        }
        found.values.toList()
    }
}
