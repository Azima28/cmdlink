package com.cmdlink.app.data

import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import java.io.File
import java.io.FileOutputStream
import java.io.OutputStream
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap

class FileTransferManager(
    private val appContext: Context,
    private val client: FilesClient,
    private val scope: CoroutineScope,
    private val onUploadComplete: (destDir: String) -> Unit,
    private val onBanner: (String) -> Unit
) {
    private val semaphore = Semaphore(2)
    private val jobs = ConcurrentHashMap<String, Job>()
    private val _state = MutableStateFlow(TransferUiState())
    val state: StateFlow<TransferUiState> = _state.asStateFlow()

    fun resolveLocalFile(uri: Uri): ResolvedLocalFile {
        val resolver = appContext.contentResolver
        var name = ""
        var size = -1L
        try {
            resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { c ->
                if (c.moveToFirst()) {
                    val nameIdx = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    if (nameIdx >= 0 && !c.isNull(nameIdx)) name = c.getString(nameIdx).orEmpty()
                    val sizeIdx = c.getColumnIndex(OpenableColumns.SIZE)
                    if (sizeIdx >= 0 && !c.isNull(sizeIdx)) size = c.getLong(sizeIdx)
                }
            }
        } catch (_: Exception) {
        }
        if (name.isBlank()) {
            name = uri.lastPathSegment?.substringAfterLast('/')?.substringAfterLast(':')?.ifBlank { "file" } ?: "file"
        }
        if (!name.contains('.')) {
            val ext = resolver.getType(uri)?.let { MimeTypeMap.getSingleton().getExtensionFromMimeType(it) }
            if (!ext.isNullOrBlank()) name = "$name.$ext"
        }
        val cleanName = name.replace(Regex("[\\\\/:*?\"<>|]"), "_").trim().ifBlank { "upload.bin" }
        return ResolvedLocalFile(uri, cleanName, if (size > 0L) size else -1L)
    }

    fun enqueueUploads(conn: HostConnection, destDir: String, uris: List<Uri>) {
        if (uris.isEmpty() || destDir.isBlank()) return
        uris.forEach { uri ->
            val info = resolveLocalFile(uri)
            val task = TransferTask(
                id = UUID.randomUUID().toString(),
                direction = TransferDirection.UPLOAD,
                fileName = info.name,
                remotePath = "${destDir.trimEnd('\\', '/')}\\${info.name}",
                remoteDir = destDir,
                localUriString = uri.toString(),
                totalBytes = info.sizeBytes
            )
            addTask(task)
            launchUpload(conn, task, uri)
        }
    }

    fun enqueueDownload(conn: HostConnection, entry: FsEntry) {
        if (entry.isDir) return
        val task = TransferTask(
            id = UUID.randomUUID().toString(),
            direction = TransferDirection.DOWNLOAD,
            fileName = entry.name,
            remotePath = entry.path,
            totalBytes = if (entry.size > 0L) entry.size else -1L
        )
        addTask(task)
        launchDownload(conn, task)
    }

    fun cancelTransfer(taskId: String) {
        jobs.remove(taskId)?.cancel()
        updateTask(taskId) { if (it.isTerminal) it else it.copy(status = TransferStatus.CANCELLED, speedBytesPerSec = 0L) }
    }

    fun retryTransfer(taskId: String, conn: HostConnection?) {
        val c = conn ?: run { onBanner("Connect to PC before retrying"); return }
        val existing = _state.value.tasks.find { it.id == taskId } ?: return
        val reset = existing.copy(status = TransferStatus.QUEUED, bytesTransferred = 0L, error = null, speedBytesPerSec = 0L)
        updateTask(taskId) { reset }
        if (existing.direction == TransferDirection.UPLOAD) launchUpload(c, reset, Uri.parse(existing.localUriString))
        else launchDownload(c, reset)
    }

    fun dismissTask(taskId: String) {
        jobs.remove(taskId)?.cancel()
        _state.update { it.copy(tasks = it.tasks.filterNot { t -> t.id == taskId }) }
    }

    fun clearFinished() = _state.update { it.copy(tasks = it.tasks.filterNot { t -> t.isTerminal }) }
    fun toggleTrayExpanded() = _state.update { it.copy(trayExpanded = !it.trayExpanded) }
    fun expandTray() = _state.update { it.copy(trayExpanded = true) }

    fun cancelAll() {
        jobs.values.forEach { it.cancel() }
        jobs.clear()
        _state.update { TransferUiState() }
    }

    private fun addTask(task: TransferTask) =
        _state.update { cur -> cur.copy(tasks = listOf(task) + cur.tasks.take(40), trayExpanded = true) }

    private fun updateTask(taskId: String, fn: (TransferTask) -> TransferTask) =
        _state.update { cur -> cur.copy(tasks = cur.tasks.map { if (it.id == taskId) fn(it) else it }) }

    private fun newProgressTracker(taskId: String): (Long, Long) -> Unit {
        var lastEmitMs = System.currentTimeMillis()
        var lastBytes = 0L
        return { done, total ->
            val now = System.currentTimeMillis()
            val elapsed = now - lastEmitMs
            if (elapsed >= PROGRESS_THROTTLE_MS || (total > 0L && done >= total)) {
                val delta = (done - lastBytes).coerceAtLeast(0L)
                val speed = if (elapsed > 0L) (delta * 1000L) / elapsed else 0L
                lastEmitMs = now
                lastBytes = done
                updateTask(taskId) { cur ->
                    if (cur.status == TransferStatus.ACTIVE) {
                        cur.copy(bytesTransferred = done, totalBytes = if (total > 0L) total else cur.totalBytes, speedBytesPerSec = speed)
                    } else cur
                }
            }
        }
    }

    private fun launchUpload(conn: HostConnection, task: TransferTask, uri: Uri) {
        val job = scope.launch(Dispatchers.IO) {
            try {
                semaphore.withPermit {
                    updateTask(task.id) { it.copy(status = TransferStatus.ACTIVE, error = null) }
                    val tracker = newProgressTracker(task.id)
                    val res = client.uploadFileStream(
                        conn = conn,
                        destDir = task.remoteDir,
                        fileName = task.fileName,
                        contentLength = task.totalBytes,
                        inputStreamProvider = {
                            appContext.contentResolver.openInputStream(uri) ?: throw IllegalStateException("Cannot read selected file")
                        },
                        onProgress = tracker
                    )
                    res.onSuccess {
                        updateTask(task.id) { cur ->
                            val finalBytes = if (cur.totalBytes > 0L) cur.totalBytes else cur.bytesTransferred
                            cur.copy(status = TransferStatus.COMPLETED, bytesTransferred = finalBytes, totalBytes = finalBytes, speedBytesPerSec = 0L)
                        }
                        onUploadComplete(task.remoteDir)
                        onBanner("Uploaded ${task.fileName}")
                    }.onFailure { err ->
                        if (err is CancellationException) throw err
                        updateTask(task.id) { it.copy(status = TransferStatus.FAILED, error = err.message ?: "Upload failed", speedBytesPerSec = 0L) }
                    }
                }
            } catch (_: CancellationException) {
                updateTask(task.id) { it.copy(status = TransferStatus.CANCELLED, speedBytesPerSec = 0L) }
            } finally {
                jobs.remove(task.id)
            }
        }
        jobs[task.id] = job
    }

    private fun launchDownload(conn: HostConnection, task: TransferTask) {
        val job = scope.launch(Dispatchers.IO) {
            var pendingUri: Uri? = null
            var targetFile: File? = null
            try {
                semaphore.withPermit {
                    updateTask(task.id) { it.copy(status = TransferStatus.ACTIVE, error = null) }
                    val sink = openDownloadSink(task.fileName)
                    pendingUri = sink.mediaUri
                    targetFile = sink.file
                    val tracker = newProgressTracker(task.id)
                    val res = sink.stream.use { out -> client.downloadFileStream(conn, task.remotePath, out, tracker) }
                    res.onSuccess { bytes ->
                        finalizeDownloadSink(pendingUri)
                        updateTask(task.id) { cur ->
                            cur.copy(
                                status = TransferStatus.COMPLETED, bytesTransferred = bytes,
                                totalBytes = if (cur.totalBytes > 0L) cur.totalBytes else bytes,
                                speedBytesPerSec = 0L, savedLocation = sink.displayPath
                            )
                        }
                        onBanner("Saved ${task.fileName} to ${sink.displayPath}")
                    }.onFailure { err ->
                        if (err is CancellationException) throw err
                        cleanupFailedDownload(pendingUri, targetFile)
                        updateTask(task.id) { it.copy(status = TransferStatus.FAILED, error = err.message ?: "Download failed", speedBytesPerSec = 0L) }
                    }
                }
            } catch (_: CancellationException) {
                cleanupFailedDownload(pendingUri, targetFile)
                updateTask(task.id) { it.copy(status = TransferStatus.CANCELLED, speedBytesPerSec = 0L) }
            } finally {
                jobs.remove(task.id)
            }
        }
        jobs[task.id] = job
    }

    private data class DownloadSink(val stream: OutputStream, val mediaUri: Uri?, val file: File?, val displayPath: String)

    private fun openDownloadSink(fileName: String): DownloadSink {
        val clean = fileName.replace(Regex("[\\\\/:*?\"<>|]"), "_").ifBlank { "download.bin" }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            val values = ContentValues().apply {
                put(MediaStore.Downloads.DISPLAY_NAME, clean)
                put(MediaStore.Downloads.RELATIVE_PATH, "${Environment.DIRECTORY_DOWNLOADS}/CmdLink")
                put(MediaStore.Downloads.IS_PENDING, 1)
            }
            val resolver = appContext.contentResolver
            val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values) ?: throw IllegalStateException("Cannot create download entry")
            val stream = resolver.openOutputStream(uri) ?: run { resolver.delete(uri, null, null); throw IllegalStateException("Cannot open download stream") }
            return DownloadSink(stream, uri, null, "Downloads/CmdLink")
        }
        @Suppress("DEPRECATION")
        val publicDir = File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS), "CmdLink")
        val targetDir = if (publicDir.exists() || publicDir.mkdirs()) publicDir else {
            File(appContext.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS) ?: appContext.filesDir, "CmdLink").apply { mkdirs() }
        }
        var target = File(targetDir, clean)
        val base = clean.substringBeforeLast('.', clean)
        val ext = if (clean.contains('.')) ".${clean.substringAfterLast('.')}" else ""
        var n = 1
        while (target.exists()) { target = File(targetDir, "$base ($n)$ext"); n++ }
        return DownloadSink(FileOutputStream(target), null, target, targetDir.name)
    }

    private fun finalizeDownloadSink(mediaUri: Uri?) {
        if (mediaUri != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            try {
                appContext.contentResolver.update(mediaUri, ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }, null, null)
            } catch (_: Exception) {}
        }
    }

    private fun cleanupFailedDownload(mediaUri: Uri?, file: File?) {
        if (mediaUri != null) try { appContext.contentResolver.delete(mediaUri, null, null) } catch (_: Exception) {}
        if (file != null && file.exists()) try { file.delete() } catch (_: Exception) {}
    }

    companion object {
        private const val PROGRESS_THROTTLE_MS = 200L
    }
}
