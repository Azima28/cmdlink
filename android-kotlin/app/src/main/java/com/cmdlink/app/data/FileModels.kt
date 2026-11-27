package com.cmdlink.app.data

import android.net.Uri

data class FsShortcut(
    val name: String,
    val path: String
)

data class FsDrive(
    val name: String,
    val path: String,
    val label: String = "",
    val freeBytes: Long = 0L,
    val totalBytes: Long = 0L
)

data class FsRoots(
    val home: String,
    val shortcuts: List<FsShortcut> = emptyList(),
    val drives: List<FsDrive> = emptyList()
)

data class FsEntry(
    val name: String,
    val path: String,
    val isDir: Boolean,
    val size: Long = 0L,
    val modifiedMs: Long = 0L,
    val extension: String = "",
    val category: String = "",
    val hidden: Boolean = false,
    val readonly: Boolean = false,
    val isProtected: Boolean = false
)

data class FsListing(
    val path: String,
    val parent: String? = null,
    val entries: List<FsEntry> = emptyList()
)

data class FsPreview(
    val path: String,
    val name: String,
    val size: Long = 0L,
    val modifiedMs: Long = 0L,
    val isBinary: Boolean = false,
    val truncated: Boolean = false,
    val content: String = ""
)

data class FileClipboard(
    val path: String,
    val name: String,
    val isDir: Boolean,
    val isCut: Boolean
)

enum class FileSortBy {
    NAME,
    MODIFIED,
    SIZE,
    TYPE
}

enum class TransferDirection { UPLOAD, DOWNLOAD }
enum class TransferStatus { QUEUED, ACTIVE, COMPLETED, FAILED, CANCELLED }

data class TransferTask(
    val id: String,
    val direction: TransferDirection,
    val fileName: String,
    val remotePath: String,
    val remoteDir: String = "",
    val localUriString: String = "",
    val totalBytes: Long = -1L,
    val bytesTransferred: Long = 0L,
    val status: TransferStatus = TransferStatus.QUEUED,
    val error: String? = null,
    val speedBytesPerSec: Long = 0L,
    val savedLocation: String = "",
    val createdAtMs: Long = System.currentTimeMillis()
) {
    val progressFraction: Float
        get() = if (totalBytes > 0L) (bytesTransferred.toFloat() / totalBytes.toFloat()).coerceIn(0f, 1f) else 0f
    val progressPercent: Int
        get() = (progressFraction * 100f).toInt().coerceIn(0, 100)
    val isTerminal: Boolean
        get() = status == TransferStatus.COMPLETED || status == TransferStatus.FAILED || status == TransferStatus.CANCELLED
}

data class TransferUiState(
    val tasks: List<TransferTask> = emptyList(),
    val trayExpanded: Boolean = true
) {
    val activeCount: Int get() = tasks.count { it.status == TransferStatus.ACTIVE || it.status == TransferStatus.QUEUED }
    val failedCount: Int get() = tasks.count { it.status == TransferStatus.FAILED }
    val completedCount: Int get() = tasks.count { it.status == TransferStatus.COMPLETED }
}

data class ResolvedLocalFile(val uri: Uri, val name: String, val sizeBytes: Long)
