package com.cmdlink.app.data

data class SavedLaptop(
    val id: String,
    val name: String,
    val alias: String = "",
    val groupId: String = "default",
    val isFavorite: Boolean = false,
    val notes: String = "",
    val irohNodeId: String = "",
    val irohRelayUrl: String = "",
    val tailscaleIp: String = "",
    val lanIp: String = "",
    val lastHost: String = "",
    val port: Int = 9876,
    val pin: String,
    val lastUsedMs: Long = System.currentTimeMillis()
) {
    val displayName: String get() = alias.ifBlank { name }
    val primaryHost: String get() = lanIp.ifBlank { tailscaleIp.ifBlank { lastHost } }
    val secondaryHost: String
        get() = when {
            tailscaleIp.isNotBlank() && lanIp.isNotBlank() && lanIp != tailscaleIp -> lanIp
            else -> ""
        }
    val hasIroh: Boolean get() = irohNodeId.isNotBlank()
}

data class ParsedPairLink(
    val name: String,
    val irohNodeId: String = "",
    val irohRelayUrl: String = "",
    val tailscaleIp: String = "",
    val lanIp: String = "",
    val port: Int = 9876,
    val pin: String
)

data class DeviceGroup(
    val id: String,
    val name: String,
    val order: Int = 0
)

data class IrohPathInfo(
    val kind: String = "unknown",
    val rttMs: Long = -1L,
    val remoteAddr: String = "",
    val relayUrl: String = ""
) {
    val isLan: Boolean get() = kind.equals("lan", ignoreCase = true)
    val isDirect: Boolean get() = kind.equals("direct", ignoreCase = true) || isLan
    val isRelay: Boolean get() = kind.equals("relay", ignoreCase = true)
    val displayLabel: String
        get() = when {
            isLan -> "Direct LAN"
            isDirect -> "Direct P2P"
            isRelay -> "Relay"
            kind.equals("mixed", ignoreCase = true) -> "Direct + Relay"
            else -> "Iroh P2P"
        }
}

enum class ProbeStatus {
    UNKNOWN,
    CHECKING,
    ONLINE_IROH_DIRECT,
    ONLINE_IROH_RELAY,
    ONLINE_IROH,
    ONLINE_LAN,
    ONLINE_TAILSCALE,
    OFFLINE;

    val isOnline: Boolean
        get() = this == ONLINE_IROH_DIRECT ||
            this == ONLINE_IROH_RELAY ||
            this == ONLINE_IROH ||
            this == ONLINE_LAN ||
            this == ONLINE_TAILSCALE
}

data class DeviceRuntimeStatus(
    val status: ProbeStatus = ProbeStatus.UNKNOWN,
    val routeLabel: String = "",
    val latencyMs: Long = -1L,
    val tailscaleStatus: String = "",
    val checkedAtMs: Long = 0L,
    val irohPathKind: String = ""
)
