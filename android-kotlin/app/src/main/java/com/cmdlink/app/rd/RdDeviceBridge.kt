package com.cmdlink.app.rd

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock

internal class RdDeviceBridge(
    context: Context,
    private val onLocalClipboardChanged: (String) -> Unit
) {
    private val appContext = context.applicationContext ?: context
    private val mainHandler = Handler(Looper.getMainLooper())
    private val connectivityManager =
        appContext.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
    private val powerManager =
        appContext.getSystemService(Context.POWER_SERVICE) as? PowerManager
    @Volatile private var clipboardManager: ClipboardManager? = null
    @Volatile private var listenerRegistered = false
    @Volatile private var suppressLocalUntilMs = 0L
    @Volatile private var lastRemoteText = ""
    @Volatile private var lastSentText = ""
    @Volatile private var lastSentMs = 0L

    private val clipListener = ClipboardManager.OnPrimaryClipChangedListener {
        if (SystemClock.uptimeMillis() < suppressLocalUntilMs) return@OnPrimaryClipChangedListener
        val text = readPlainTextInternal()
        if (text.isEmpty()) return@OnPrimaryClipChangedListener
        if (text == lastRemoteText && SystemClock.uptimeMillis() < suppressLocalUntilMs + 1500L) return@OnPrimaryClipChangedListener
        if (text == lastSentText && (SystemClock.uptimeMillis() - lastSentMs) < 1200L) return@OnPrimaryClipChangedListener
        lastSentText = text
        lastSentMs = SystemClock.uptimeMillis()
        onLocalClipboardChanged(text)
    }

    fun isNetworkMetered(): Boolean {
        val cm = connectivityManager ?: return false
        return try {
            if (cm.isActiveNetworkMetered) return true
            val net = cm.activeNetwork ?: return false
            val caps = cm.getNetworkCapabilities(net) ?: return false
            caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)
        } catch (_: Throwable) {
            false
        }
    }

    fun setClipboardListenerActive(active: Boolean) {
        mainHandler.post {
            val cm = ensureClipboardManager() ?: return@post
            try {
                if (active && !listenerRegistered) {
                    cm.addPrimaryClipChangedListener(clipListener)
                    listenerRegistered = true
                } else if (!active && listenerRegistered) {
                    cm.removePrimaryClipChangedListener(clipListener)
                    listenerRegistered = false
                }
            } catch (_: Throwable) {
            }
        }
    }

    fun readPlainText(): String = readPlainTextInternal()

    fun markSentToPc(text: String) {
        lastSentText = text
        lastSentMs = SystemClock.uptimeMillis()
    }

    fun writeFromRemote(text: String): Boolean {
        if (text.isEmpty()) return false
        val now = SystemClock.uptimeMillis()
        if (text == lastSentText && (now - lastSentMs) < 2500L) return false
        if (text == lastRemoteText && now < suppressLocalUntilMs) return false
        lastRemoteText = text
        suppressLocalUntilMs = now + 1500L
        mainHandler.post {
            val cm = ensureClipboardManager() ?: return@post
            try {
                suppressLocalUntilMs = SystemClock.uptimeMillis() + 1500L
                cm.setPrimaryClip(ClipData.newPlainText("CmdLink", text))
            } catch (_: Throwable) {
            }
        }
        return true
    }

    fun release() {
        setClipboardListenerActive(false)
    }

    fun readThermalLevel(): Int {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return 0
        return try {
            when (powerManager?.currentThermalStatus ?: PowerManager.THERMAL_STATUS_NONE) {
                PowerManager.THERMAL_STATUS_NONE -> 0
                PowerManager.THERMAL_STATUS_LIGHT -> 1
                PowerManager.THERMAL_STATUS_MODERATE -> 2
                PowerManager.THERMAL_STATUS_SEVERE -> 3
                else -> 4
            }
        } catch (_: Throwable) {
            0
        }
    }

    private fun ensureClipboardManager(): ClipboardManager? {
        clipboardManager?.let { return it }
        return try {
            (appContext.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager)?.also {
                clipboardManager = it
            }
        } catch (_: Throwable) {
            null
        }
    }

    private fun readPlainTextInternal(): String {
        val cm = ensureClipboardManager() ?: return ""
        return try {
            val clip = cm.primaryClip ?: return ""
            if (clip.itemCount <= 0) return ""
            clip.getItemAt(0)?.coerceToText(appContext)?.toString().orEmpty()
        } catch (_: Throwable) {
            ""
        }
    }
}
