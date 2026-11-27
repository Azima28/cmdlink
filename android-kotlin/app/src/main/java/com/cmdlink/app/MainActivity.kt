package com.cmdlink.app

import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.mutableStateOf
import com.cmdlink.app.data.IrohBridge
import com.cmdlink.app.ui.AppRoot

class MainActivity : ComponentActivity() {
    private val pendingDeepLink = mutableStateOf<String?>(null)
    private val pendingShareUris = mutableStateOf<List<Uri>>(emptyList())
    private var connectivityManager: ConnectivityManager? = null
    private var networkCallback: ConnectivityManager.NetworkCallback? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        IrohBridge.init(applicationContext)
        IrohBridge.initIdentity(applicationContext)
        registerNetworkWatcher()
        if (savedInstanceState == null) {
            handleIncomingIntent(intent)
        }
        applySystemBars(dark = true)
        setContent {
            AppRoot(
                incomingPairLink = pendingDeepLink.value,
                onConsumedPairLink = {
                    pendingDeepLink.value = null
                    intent?.data = null
                },
                incomingShareUris = pendingShareUris.value,
                onConsumedShareUris = { pendingShareUris.value = emptyList() },
                onThemeChanged = { dark -> applySystemBars(dark) }
            )
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleIncomingIntent(intent)
    }

    override fun onDestroy() {
        unregisterNetworkWatcher()
        super.onDestroy()
    }

    private fun registerNetworkWatcher() {
        try {
            val cm = getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager ?: return
            val cb = object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) {
                    IrohBridge.notifyNetworkChange()
                }

                override fun onLost(network: Network) {
                    IrohBridge.notifyNetworkChange()
                }

                override fun onLinkPropertiesChanged(network: Network, linkProperties: LinkProperties) {
                    IrohBridge.notifyNetworkChange()
                }
            }
            cm.registerDefaultNetworkCallback(cb)
            connectivityManager = cm
            networkCallback = cb
        } catch (_: Exception) {
        }
    }

    private fun unregisterNetworkWatcher() {
        val cm = connectivityManager
        val cb = networkCallback
        if (cm != null && cb != null) {
            try {
                cm.unregisterNetworkCallback(cb)
            } catch (_: Exception) {
            }
        }
        connectivityManager = null
        networkCallback = null
    }

    private fun handleIncomingIntent(intent: Intent?) {
        if (intent == null) return
        val data = intent.dataString
        if (!data.isNullOrBlank() && data.startsWith("cmdlink://pair", ignoreCase = true)) {
            pendingDeepLink.value = data
            return
        }
        when (intent.action) {
            Intent.ACTION_SEND -> {
                val uris = extractSendUris(intent, multiple = false)
                if (uris.isNotEmpty()) {
                    pendingShareUris.value = uris
                } else {
                    val sharedText = intent.getStringExtra(Intent.EXTRA_TEXT).orEmpty()
                    if (sharedText.contains("cmdlink://pair", ignoreCase = true)) {
                        pendingDeepLink.value = sharedText
                    }
                }
            }
            Intent.ACTION_SEND_MULTIPLE -> {
                val uris = extractSendUris(intent, multiple = true)
                if (uris.isNotEmpty()) pendingShareUris.value = uris
            }
        }
    }

    private fun extractSendUris(intent: Intent, multiple: Boolean): List<Uri> {
        val result = LinkedHashSet<Uri>()
        if (multiple) {
            val list: ArrayList<Uri>? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)
            } else {
                @Suppress("DEPRECATION")
                intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM)
            }
            list?.forEach { result.add(it) }
        } else {
            val single: Uri? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
            } else {
                @Suppress("DEPRECATION")
                intent.getParcelableExtra(Intent.EXTRA_STREAM)
            }
            if (single != null) result.add(single)
        }
        val clip = intent.clipData
        if (clip != null) {
            for (i in 0 until clip.itemCount) {
                clip.getItemAt(i)?.uri?.let { result.add(it) }
            }
        }
        return result.toList()
    }

    private fun applySystemBars(dark: Boolean) {
        if (dark) {
            enableEdgeToEdge(
                statusBarStyle = SystemBarStyle.dark(Color.parseColor("#0B0E14")),
                navigationBarStyle = SystemBarStyle.dark(Color.parseColor("#0B0E14"))
            )
        } else {
            enableEdgeToEdge(
                statusBarStyle = SystemBarStyle.light(
                    Color.parseColor("#F6F8FB"),
                    Color.parseColor("#0B0E14")
                ),
                navigationBarStyle = SystemBarStyle.light(
                    Color.parseColor("#F6F8FB"),
                    Color.parseColor("#0B0E14")
                )
            )
        }
    }
}
