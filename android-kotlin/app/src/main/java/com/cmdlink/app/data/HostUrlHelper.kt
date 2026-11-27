package com.cmdlink.app.data

import android.net.Uri

object HostUrlHelper {
    fun sanitizeHostAndPort(rawHost: String, rawPort: String): Pair<String, Int> {
        var cleaned = rawHost.trim()
            .removePrefix("http://").removePrefix("https://")
            .removePrefix("ws://").removePrefix("wss://")
            .substringBefore('/').trim()
        var port = rawPort.trim().toIntOrNull() ?: 9876
        if (cleaned.count { it == ':' } == 1) {
            val idx = cleaned.indexOf(':')
            val maybePort = cleaned.substring(idx + 1).toIntOrNull()
            if (maybePort != null && maybePort in 1..65535) {
                port = maybePort
                cleaned = cleaned.substring(0, idx).trim()
            }
        }
        return cleaned to port
    }

    /** Parses `cmdlink://pair?name=...&iroh=...&relay=...&lan=...&ts=...&port=...&pin=...`. */
    fun parsePairingUri(raw: String): ParsedPairLink? {
        val idx = raw.indexOf("cmdlink://pair", ignoreCase = true)
        if (idx < 0) return null
        val uriText = raw.substring(idx).trimStart().split(Regex("\\s+")).firstOrNull()
            ?.trimEnd('>', '"', '\'', ',', ';') ?: return null
        val uri = try { Uri.parse(uriText) } catch (_: Exception) { return null }

        val pin = uri.getQueryParameter("pin")?.trim().orEmpty()
        val iroh = (uri.getQueryParameter("iroh") ?: uri.getQueryParameter("node_id"))?.trim().orEmpty()
        val relay = uri.getQueryParameter("relay")?.trim().orEmpty()
        val ts = uri.getQueryParameter("ts")?.trim().orEmpty()
        val lan = uri.getQueryParameter("lan")?.trim().orEmpty()
        val fallbackHost = uri.getQueryParameter("host")?.trim().orEmpty()
        val port = uri.getQueryParameter("port")?.trim()?.toIntOrNull()?.takeIf { it in 1..65535 } ?: 9876
        val name = uri.getQueryParameter("name")?.trim().orEmpty()

        val resolvedLan = lan.ifBlank { if (fallbackHost.isNotBlank() && !isTailscaleIp(fallbackHost)) fallbackHost else "" }
        val resolvedTs = ts.ifBlank { if (isTailscaleIp(fallbackHost)) fallbackHost else "" }

        if (pin.length < 4 || (iroh.isBlank() && resolvedTs.isBlank() && resolvedLan.isBlank())) return null
        return ParsedPairLink(
            name = name.ifBlank { resolvedLan.ifBlank { resolvedTs.ifBlank { iroh.take(12) } } },
            irohNodeId = iroh,
            irohRelayUrl = relay,
            tailscaleIp = resolvedTs,
            lanIp = resolvedLan,
            port = port,
            pin = pin
        )
    }

    fun enrichWithVerify(conn: HostConnection, info: VerifyInfo): HostConnection {
        val isLocalIroh = conn.activeRoute == "iroh" || (conn.irohLocalPort > 0 && conn.host == "127.0.0.1")
        val alt = when {
            isLocalIroh -> info.lanIp.ifBlank { info.tailscaleIp.ifBlank { conn.altHost } }
            conn.host == info.tailscaleIp && info.lanIp.isNotBlank() -> info.lanIp
            conn.host == info.lanIp && info.tailscaleIp.isNotBlank() -> info.tailscaleIp
            info.tailscaleIp.isNotBlank() && conn.host != info.tailscaleIp -> info.tailscaleIp
            info.lanIp.isNotBlank() && conn.host != info.lanIp -> info.lanIp
            else -> conn.altHost
        }
        return conn.copy(
            hostName = info.hostName.ifBlank { conn.hostName },
            altHost = alt,
            irohNodeId = info.irohNodeId.ifBlank { conn.irohNodeId },
            irohRelayUrl = info.irohRelayUrl.ifBlank { conn.irohRelayUrl }
        )
    }

    fun toSavedLaptop(conn: HostConnection, info: VerifyInfo, existing: SavedLaptop? = null): SavedLaptop {
        val isLocalIroh = conn.activeRoute == "iroh" || (conn.irohLocalPort > 0 && conn.host == "127.0.0.1")
        val ts = info.tailscaleIp.ifBlank {
            if (!isLocalIroh && isTailscaleIp(conn.host)) conn.host
            else if (isTailscaleIp(conn.altHost)) conn.altHost else existing?.tailscaleIp.orEmpty()
        }
        val lan = info.lanIp.ifBlank {
            if (!isLocalIroh && conn.host.isNotBlank() && !isTailscaleIp(conn.host)) conn.host
            else if (conn.altHost.isNotBlank() && !isTailscaleIp(conn.altHost)) conn.altHost else existing?.lanIp.orEmpty()
        }
        val irohId = info.irohNodeId.ifBlank { conn.irohNodeId }.ifBlank { existing?.irohNodeId.orEmpty() }
        val relay = info.irohRelayUrl.ifBlank { conn.irohRelayUrl }.ifBlank { existing?.irohRelayUrl.orEmpty() }
        val remotePort = if (isLocalIroh) {
            info.port.takeIf { it in 1..65535 } ?: existing?.port ?: 9876
        } else {
            conn.port.takeIf { it in 1..65535 } ?: info.port.takeIf { it in 1..65535 } ?: 9876
        }
        val lastHost = if (isLocalIroh) lan.ifBlank { ts.ifBlank { existing?.lastHost.orEmpty() } } else conn.host
        val stableName = info.hostName.ifBlank {
            conn.hostName.ifBlank { existing?.name.orEmpty().ifBlank { lastHost.ifBlank { irohId.take(12) } } }
        }
        val id = existing?.id?.ifBlank { null } ?: (stableName.lowercase() + ":" + remotePort)
        return SavedLaptop(
            id = id,
            name = stableName,
            alias = existing?.alias.orEmpty(),
            groupId = existing?.groupId?.ifBlank { "default" } ?: "default",
            isFavorite = existing?.isFavorite ?: false,
            notes = existing?.notes.orEmpty(),
            irohNodeId = irohId,
            irohRelayUrl = relay,
            tailscaleIp = ts,
            lanIp = lan,
            lastHost = lastHost,
            port = remotePort,
            pin = conn.pin,
            lastUsedMs = System.currentTimeMillis()
        )
    }

    fun isTailscaleIp(host: String): Boolean {
        if (host.endsWith(".ts.net", ignoreCase = true)) return true
        val parts = host.split('.')
        if (parts.size != 4) return false
        val first = parts[0].toIntOrNull() ?: return false
        val second = parts[1].toIntOrNull() ?: return false
        return first == 100 && second in 64..127
    }
}
