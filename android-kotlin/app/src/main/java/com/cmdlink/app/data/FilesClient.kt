package com.cmdlink.app.data

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import okhttp3.MediaType
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Request
import okhttp3.RequestBody
import okhttp3.RequestBody.Companion.toRequestBody
import okio.BufferedSink
import org.json.JSONArray
import org.json.JSONObject
import java.io.InputStream
import java.io.OutputStream
import java.net.URLEncoder
import kotlin.coroutines.coroutineContext

class FileApiException(val httpCode: Int, message: String) : IllegalStateException(message)

class FilesClient {
    private val jsonMedia = "application/json; charset=utf-8".toMediaType()
    private val octetMedia = "application/octet-stream".toMediaType()
    private val http = HttpPool.filesClient
    private val transferHttp = HttpPool.transferClient

    suspend fun getRoots(conn: HostConnection): Result<FsRoots> = withContext(Dispatchers.IO) {
        runCatching {
            val json = executeGet(conn, "/api/fs/roots")
            val shortcutsArr = json.optJSONArray("shortcuts") ?: JSONArray()
            val shortcuts = List(shortcutsArr.length()) { i ->
                val o = shortcutsArr.getJSONObject(i)
                FsShortcut(name = o.optStr("name"), path = o.optStr("path"))
            }
            val drivesArr = json.optJSONArray("drives") ?: JSONArray()
            val drives = List(drivesArr.length()) { i ->
                val o = drivesArr.getJSONObject(i)
                FsDrive(
                    name = o.optStr("name"),
                    path = o.optStr("path"),
                    label = o.optStr("label"),
                    freeBytes = o.optLong("free_bytes", o.optLong("freeBytes", 0L)),
                    totalBytes = o.optLong("total_bytes", o.optLong("totalBytes", 0L))
                )
            }
            FsRoots(
                home = json.optStr("home").ifBlank { json.optStr("default_path", json.optStr("defaultPath")) },
                shortcuts = shortcuts,
                drives = drives
            )
        }.onFailure { if (it is CancellationException) throw it }
    }

    suspend fun listDir(
        conn: HostConnection,
        path: String = "",
        includeHidden: Boolean = false
    ): Result<FsListing> = withContext(Dispatchers.IO) {
        runCatching {
            val qPath = encodeQuery(path)
            val qHidden = if (includeHidden) "1" else "0"
            val json = executeGet(conn, "/api/fs/list?path=$qPath&hidden=$qHidden")
            val parent = if (json.isNull("parent")) null else json.optString("parent", "").ifBlank { null }
            val arr = json.optJSONArray("entries") ?: JSONArray()
            val entries = List(arr.length()) { i -> parseEntry(arr.getJSONObject(i)) }
            FsListing(
                path = json.optStr("path", path),
                parent = parent,
                entries = entries
            )
        }.onFailure { if (it is CancellationException) throw it }
    }

    suspend fun mkdir(conn: HostConnection, parent: String, name: String): Result<Unit> =
        executePost(
            conn,
            "/api/fs/mkdir",
            JSONObject().put("parent", parent).put("name", name)
        )

    suspend fun touch(
        conn: HostConnection,
        parent: String,
        name: String,
        content: String? = null
    ): Result<Unit> = executePost(
        conn,
        "/api/fs/touch",
        JSONObject().put("parent", parent).put("name", name).apply {
            if (content != null) put("content", content)
        }
    )

    suspend fun rename(conn: HostConnection, path: String, newName: String): Result<Unit> =
        executePost(
            conn,
            "/api/fs/rename",
            JSONObject().put("path", path).put("new_name", newName)
        )

    suspend fun copy(conn: HostConnection, src: String, destDir: String): Result<Unit> =
        executePost(
            conn,
            "/api/fs/copy",
            JSONObject().put("src", src).put("dest_dir", destDir)
        )

    suspend fun move(conn: HostConnection, src: String, destDir: String): Result<Unit> =
        executePost(
            conn,
            "/api/fs/move",
            JSONObject().put("src", src).put("dest_dir", destDir)
        )

    suspend fun delete(conn: HostConnection, path: String, confirmRecursive: Boolean = false): Result<Unit> =
        executePost(
            conn,
            "/api/fs/delete",
            JSONObject().put("path", path).put("confirm_recursive", confirmRecursive)
        )

    suspend fun openOnPc(conn: HostConnection, remotePath: String): Result<Unit> =
        executePost(
            conn,
            "/api/fs/open",
            JSONObject().put("path", remotePath)
        )

    suspend fun uploadFileStream(
        conn: HostConnection,
        destDir: String,
        fileName: String,
        contentLength: Long,
        inputStreamProvider: () -> InputStream,
        onProgress: (bytesSent: Long, totalBytes: Long) -> Unit
    ): Result<String> = withContext(Dispatchers.IO) {
        runCatching {
            val cleanName = fileName.ifBlank { "upload.bin" }
            val job = coroutineContext[Job]
            val body = object : RequestBody() {
                override fun contentType(): MediaType = octetMedia
                override fun contentLength(): Long = if (contentLength >= 0L) contentLength else -1L
                override fun isOneShot(): Boolean = true
                override fun writeTo(sink: BufferedSink) {
                    val buf = ByteArray(TRANSFER_CHUNK_BYTES)
                    var sent = 0L
                    inputStreamProvider().use { input ->
                        while (true) {
                            if (job?.isCancelled == true || Thread.currentThread().isInterrupted) {
                                throw CancellationException("Upload cancelled")
                            }
                            val n = input.read(buf)
                            if (n < 0) break
                            if (n > 0) {
                                sink.write(buf, 0, n)
                                sent += n
                                onProgress(sent, contentLength)
                            }
                        }
                        sink.flush()
                        onProgress(sent, if (contentLength >= 0L) contentLength else sent)
                    }
                }
            }
            val qDir = encodeQuery(destDir)
            val qName = encodeQuery(cleanName)
            val req = Request.Builder()
                .url("${conn.baseHttpUrl}/api/fs/upload?dir=$qDir&name=$qName&conflict=rename")
                .header("Authorization", "Bearer ${conn.pin}")
                .header("Connection", "close")
                .post(body)
                .build()
            val call = transferHttp.newCall(req)
            val reg = job?.invokeOnCompletion { if (it != null) call.cancel() }
            try {
                call.execute().use { resp ->
                    val respText = resp.body?.string().orEmpty()
                    if (!resp.isSuccessful) throw FileApiException(resp.code, parseError(resp.code, respText))
                    if (respText.isBlank()) cleanName
                    else try {
                        JSONObject(respText).optStr("path").ifBlank { cleanName }
                    } catch (_: Exception) {
                        cleanName
                    }
                }
            } finally {
                reg?.dispose()
            }
        }.onFailure { if (it is CancellationException) throw it }
    }

    suspend fun downloadFileStream(
        conn: HostConnection,
        remotePath: String,
        outputStream: OutputStream,
        onProgress: (bytesRead: Long, totalBytes: Long) -> Unit
    ): Result<Long> = withContext(Dispatchers.IO) {
        runCatching {
            val job = coroutineContext[Job]
            val req = Request.Builder()
                .url("${conn.baseHttpUrl}/api/fs/download?path=${encodeQuery(remotePath)}")
                .header("Authorization", "Bearer ${conn.pin}")
                .header("Connection", "close")
                .get()
                .build()
            val call = transferHttp.newCall(req)
            val reg = job?.invokeOnCompletion { if (it != null) call.cancel() }
            try {
                call.execute().use { resp ->
                    val body = resp.body
                    if (!resp.isSuccessful || body == null) {
                        val errText = body?.charStream()?.use { r ->
                            val chars = CharArray(4096)
                            val count = r.read(chars)
                            if (count > 0) String(chars, 0, count) else ""
                        }.orEmpty()
                        throw FileApiException(resp.code, parseError(resp.code, errText))
                    }
                    val total = body.contentLength().let { len ->
                        if (len >= 0L) len else resp.header("Content-Length")?.toLongOrNull() ?: -1L
                    }
                    val buf = ByteArray(TRANSFER_CHUNK_BYTES)
                    var downloaded = 0L
                    body.byteStream().use { input ->
                        while (true) {
                            coroutineContext.ensureActive()
                            val n = input.read(buf)
                            if (n < 0) break
                            if (n > 0) {
                                outputStream.write(buf, 0, n)
                                downloaded += n
                                onProgress(downloaded, total)
                            }
                        }
                    }
                    outputStream.flush()
                    downloaded
                }
            } finally {
                reg?.dispose()
            }
        }.onFailure { if (it is CancellationException) throw it }
    }

    suspend fun preview(conn: HostConnection, path: String): Result<FsPreview> =
        withContext(Dispatchers.IO) {
            runCatching {
                val json = executeGet(conn, "/api/fs/preview?path=${encodeQuery(path)}")
                val fallbackName = path.substringAfterLast('\\').substringAfterLast('/')
                FsPreview(
                    path = json.optStr("path", path),
                    name = json.optStr("name", fallbackName),
                    size = json.optLong("size", 0L),
                    modifiedMs = json.optLong("modified_ms", json.optLong("modifiedMs", 0L)),
                    isBinary = json.optBoolean("is_binary", json.optBoolean("isBinary", false)),
                    truncated = json.optBoolean("truncated", false),
                    content = if (json.isNull("content")) "" else json.optString("content", "")
                )
            }.onFailure { if (it is CancellationException) throw it }
        }

    private suspend fun executeGet(conn: HostConnection, path: String): JSONObject {
        val req = Request.Builder()
            .url("${conn.baseHttpUrl}$path")
            .header("Authorization", "Bearer ${conn.pin}")
            .header("Connection", "close")
            .get()
            .build()
        val call = http.newCall(req)
        val reg = coroutineContext[Job]?.invokeOnCompletion { if (it != null) call.cancel() }
        try {
            call.execute().use { resp ->
                val body = resp.body?.string().orEmpty()
                if (!resp.isSuccessful) throw FileApiException(resp.code, parseError(resp.code, body))
                if (body.isBlank()) throw IllegalStateException("Empty response from PC")
                return JSONObject(body)
            }
        } finally {
            reg?.dispose()
        }
    }

    private suspend fun executePost(
        conn: HostConnection,
        path: String,
        payload: JSONObject
    ): Result<Unit> = withContext(Dispatchers.IO) {
        runCatching {
            val req = Request.Builder()
                .url("${conn.baseHttpUrl}$path")
                .header("Authorization", "Bearer ${conn.pin}")
                .header("Connection", "close")
                .post(payload.toString().toRequestBody(jsonMedia))
                .build()
            val call = http.newCall(req)
            val reg = coroutineContext[Job]?.invokeOnCompletion { if (it != null) call.cancel() }
            try {
                call.execute().use { resp ->
                    val body = resp.body?.string().orEmpty()
                    if (!resp.isSuccessful) throw FileApiException(resp.code, parseError(resp.code, body))
                }
            } finally {
                reg?.dispose()
            }
        }.onFailure { if (it is CancellationException) throw it }
    }

    private fun parseEntry(o: JSONObject): FsEntry = FsEntry(
        name = o.optStr("name"),
        path = o.optStr("path"),
        isDir = o.optBoolean("is_dir", o.optBoolean("isDir", false)),
        size = o.optLong("size", 0L),
        modifiedMs = o.optLong("modified_ms", o.optLong("modifiedMs", 0L)),
        extension = o.optStr("extension"),
        category = o.optStr("category"),
        hidden = o.optBoolean("hidden", false),
        readonly = o.optBoolean("readonly", false),
        isProtected = o.optBoolean("is_protected", o.optBoolean("isProtected", o.optBoolean("protected", false)))
    )

    private fun encodeQuery(value: String): String =
        URLEncoder.encode(value, "UTF-8").replace("+", "%20")

    private fun parseError(code: Int, body: String): String {
        try {
            val msg = JSONObject(body).optStr("error")
            if (msg.isNotBlank()) return msg
        } catch (_: Exception) {
        }
        return when (code) {
            401 -> "Invalid PIN"
            403 -> "Access denied on laptop"
            404 -> "Path not found"
            409 -> "Target already exists"
            else -> "File API returned HTTP $code"
        }
    }

    private fun JSONObject.optStr(key: String, def: String = ""): String =
        if (isNull(key)) def else optString(key, def)

    companion object {
        private const val TRANSFER_CHUNK_BYTES = 64 * 1024
    }
}
