package com.cmdlink.app.ui

import com.cmdlink.app.data.FileApiException
import com.cmdlink.app.data.FileClipboard
import com.cmdlink.app.data.FileSortBy
import com.cmdlink.app.data.FilesClient
import com.cmdlink.app.data.FsEntry
import com.cmdlink.app.data.FsListing
import com.cmdlink.app.data.FsRoots
import com.cmdlink.app.data.HostConnection
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

class FilesController(
    private val client: FilesClient,
    private val scope: CoroutineScope,
    private val connProvider: () -> HostConnection?,
    private val currentState: () -> FilesUiState,
    private val updateState: ((FilesUiState) -> FilesUiState) -> Unit,
    private val onBanner: (String) -> Unit
) {
    private var rootsJob: Job? = null
    private var openDirJob: Job? = null
    private var filterSortJob: Job? = null
    private var explicitNavRequested = false

    fun reset() {
        rootsJob?.cancel(); rootsJob = null
        openDirJob?.cancel(); openDirJob = null
        filterSortJob?.cancel(); filterSortJob = null
        explicitNavRequested = false
        updateState { FilesUiState() }
    }

    fun ensureLoaded() {
        val conn = connProvider() ?: return
        val st = currentState()
        if (st.roots == null) {
            loadRootsAndOpen(conn, true)
        } else if (st.currentPath.isBlank() || (st.rawEntries.isEmpty() && !st.loading)) {
            val start = st.currentPath.ifBlank { defaultInitialPath(st.roots) }
            openDirInternal(start, allowFallback = st.currentPath.isBlank(), explicit = false)
        }
    }

    private fun loadRootsAndOpen(conn: HostConnection, openHome: Boolean) {
        rootsJob?.cancel()
        rootsJob = scope.launch {
            updateState { it.copy(loading = true, error = null) }
            client.getRoots(conn)
                .onSuccess { roots ->
                    updateState { it.copy(roots = roots) }
                    val cur = currentState()
                    if (openHome && !explicitNavRequested && cur.currentPath.isBlank()) {
                        openDirInternal(defaultInitialPath(roots), allowFallback = true, explicit = false)
                    } else if (openDirJob?.isActive != true) {
                        updateState { it.copy(loading = false) }
                    }
                }
                .onFailure { err ->
                    if (err is CancellationException) throw err
                    updateState { it.copy(loading = false, error = err.message ?: "Failed to load drives") }
                }
        }
    }

    fun openDir(path: String, overrideHidden: Boolean? = null) {
        val cur = currentState()
        val allowFallback = cur.rawEntries.isEmpty() &&
            (cur.currentPath.isBlank() || (cur.error != null && !sameWinPath(cur.currentPath, path)))
        openDirInternal(path, overrideHidden, allowFallback = allowFallback, explicit = true)
    }

    private fun openDirInternal(
        path: String,
        overrideHidden: Boolean? = null,
        allowFallback: Boolean,
        explicit: Boolean
    ) {
        val conn = connProvider() ?: return
        if (explicit) explicitNavRequested = true
        val showHidden = overrideHidden ?: currentState().showHidden
        openDirJob?.cancel()
        filterSortJob?.cancel()
        openDirJob = scope.launch {
            updateState { it.copy(loading = true, error = null) }
            val primaryRes = client.listDir(conn, path, showHidden)
            primaryRes.onSuccess { listing ->
                applyListingSuccess(listing)
                return@launch
            }
            val primaryErr = primaryRes.exceptionOrNull() ?: IllegalStateException("Failed to open folder")
            if (primaryErr is CancellationException) throw primaryErr

            if (allowFallback && isRecoverablePathError(primaryErr)) {
                val roots = currentState().roots ?: client.getRoots(conn).getOrNull()?.also { r ->
                    updateState { it.copy(roots = r) }
                }
                val candidates = buildFallbackCandidates(path, roots)
                var lastErr: Throwable = primaryErr
                for (candidate in candidates) {
                    val retryRes = client.listDir(conn, candidate, showHidden)
                    val retryListing = retryRes.getOrNull()
                    if (retryListing != null) {
                        applyListingSuccess(retryListing)
                        if (explicit && !sameWinPath(path, retryListing.path)) {
                            val reason = primaryErr.message ?: "Folder unavailable"
                            onBanner("$reason - opened ${retryListing.path}")
                        }
                        return@launch
                    }
                    val err = retryRes.exceptionOrNull()
                    if (err is CancellationException) throw err
                    if (err != null) {
                        lastErr = err
                        if (!isRecoverablePathError(err)) break
                    }
                }
                handleOpenDirFailure(path, lastErr)
            } else {
                handleOpenDirFailure(path, primaryErr)
            }
        }
    }

    private suspend fun applyListingSuccess(listing: FsListing) {
        val snapshot = currentState()
        val sorted = computeSortedEntries(listing.entries, snapshot.searchQuery, snapshot.sortBy, snapshot.sortAscending)
        updateState { cur ->
            val finalEntries = if (cur.searchQuery == snapshot.searchQuery &&
                cur.sortBy == snapshot.sortBy &&
                cur.sortAscending == snapshot.sortAscending
            ) sorted else filterAndSortEntries(listing.entries, cur.searchQuery, cur.sortBy, cur.sortAscending)
            cur.copy(
                currentPath = listing.path,
                parentPath = listing.parent,
                rawEntries = listing.entries,
                entries = finalEntries,
                loading = false,
                error = null
            )
        }
    }

    private fun handleOpenDirFailure(attemptedPath: String, err: Throwable) {
        val msg = err.message ?: "Failed to open folder"
        val cur = currentState()
        val keepCurrentDir = cur.rawEntries.isNotEmpty() ||
            (cur.currentPath.isNotBlank() && !sameWinPath(cur.currentPath, attemptedPath) && cur.error == null)
        if (keepCurrentDir) {
            updateState { it.copy(loading = false) }
            onBanner(msg)
        } else {
            updateState { it.copy(loading = false, error = msg) }
        }
    }

    private fun buildFallbackCandidates(failedPath: String, roots: FsRoots?): List<String> {
        val seen = HashSet<String>()
        seen.add(normalizeWinPath(failedPath))
        val out = ArrayList<String>()
        fun addCandidate(raw: String?) {
            val trimmed = raw?.trim().orEmpty()
            if (trimmed.isEmpty()) return
            if (seen.add(normalizeWinPath(trimmed))) out.add(trimmed)
        }
        addCandidate(defaultDrivePath(roots))
        addCandidate("C:\\")
        roots?.drives?.forEach { addCandidate(it.path) }
        return out
    }

    fun navigateUp() { currentState().parentPath?.let { openDir(it) } }
    fun refresh() {
        val conn = connProvider() ?: return
        val path = currentState().currentPath
        if (path.isBlank()) {
            explicitNavRequested = false
            loadRootsAndOpen(conn, true)
        } else {
            openDirInternal(path, allowFallback = false, explicit = true)
        }
    }

    fun setSearchQuery(query: String) {
        filterSortJob?.cancel()
        val cur = currentState()
        if (cur.rawEntries.size < 150) {
            updateState { it.copy(searchQuery = query, entries = filterAndSortEntries(it.rawEntries, query, it.sortBy, it.sortAscending)) }
            return
        }
        updateState { it.copy(searchQuery = query) }
        val raw = cur.rawEntries; val sortBy = cur.sortBy; val asc = cur.sortAscending
        filterSortJob = scope.launch {
            val sorted = withContext(Dispatchers.Default) { filterAndSortEntries(raw, query, sortBy, asc) }
            updateState { latest ->
                if (latest.searchQuery == query && latest.sortBy == sortBy && latest.sortAscending == asc && latest.rawEntries === raw) {
                    latest.copy(entries = sorted)
                } else latest
            }
        }
    }

    fun setSort(sortBy: FileSortBy) {
        filterSortJob?.cancel()
        val cur = currentState()
        val nextAsc = if (cur.sortBy == sortBy) !cur.sortAscending else true
        if (cur.rawEntries.size < 150) {
            updateState { it.copy(sortBy = sortBy, sortAscending = nextAsc, entries = filterAndSortEntries(it.rawEntries, it.searchQuery, sortBy, nextAsc)) }
            return
        }
        updateState { it.copy(sortBy = sortBy, sortAscending = nextAsc) }
        val raw = cur.rawEntries; val query = cur.searchQuery
        filterSortJob = scope.launch {
            val sorted = withContext(Dispatchers.Default) { filterAndSortEntries(raw, query, sortBy, nextAsc) }
            updateState { latest ->
                if (latest.searchQuery == query && latest.sortBy == sortBy && latest.sortAscending == nextAsc && latest.rawEntries === raw) {
                    latest.copy(entries = sorted)
                } else latest
            }
        }
    }

    private suspend fun computeSortedEntries(raw: List<FsEntry>, query: String, sortBy: FileSortBy, ascending: Boolean): List<FsEntry> =
        if (raw.size >= 150) withContext(Dispatchers.Default) { filterAndSortEntries(raw, query, sortBy, ascending) }
        else filterAndSortEntries(raw, query, sortBy, ascending)

    fun toggleShowHidden() {
        val next = !currentState().showHidden
        updateState { it.copy(showHidden = next) }
        val path = currentState().currentPath
        if (path.isNotBlank()) openDir(path, next)
    }

    fun createFolder(name: String) {
        val conn = connProvider() ?: return
        val parent = currentState().currentPath.ifBlank { return }
        val clean = name.trim().ifBlank { return }
        scope.launch {
            client.mkdir(conn, parent, clean)
                .onSuccess { onBanner("Created folder $clean"); openDir(parent) }
                .onFailure { err -> onBanner(err.message ?: "Create folder failed") }
        }
    }

    fun createFile(name: String, content: String?) {
        val conn = connProvider() ?: return
        val parent = currentState().currentPath.ifBlank { return }
        val clean = name.trim().ifBlank { return }
        scope.launch {
            client.touch(conn, parent, clean, content)
                .onSuccess { onBanner("Created file $clean"); openDir(parent) }
                .onFailure { err -> onBanner(err.message ?: "Create file failed") }
        }
    }

    fun renameEntry(entry: FsEntry, newName: String) {
        val conn = connProvider() ?: return
        val clean = newName.trim().ifBlank { return }
        scope.launch {
            client.rename(conn, entry.path, clean)
                .onSuccess { onBanner("Renamed to $clean"); refresh() }
                .onFailure { err -> onBanner(err.message ?: "Rename failed") }
        }
    }

    fun copyToClipboard(entry: FsEntry) {
        updateState { it.copy(clipboard = FileClipboard(entry.path, entry.name, entry.isDir, isCut = false)) }
        onBanner("Copied ${entry.name} to clipboard")
    }

    fun cutToClipboard(entry: FsEntry) {
        if (entry.isProtected) { onBanner("Protected system path cannot be moved"); return }
        updateState { it.copy(clipboard = FileClipboard(entry.path, entry.name, entry.isDir, isCut = true)) }
        onBanner("Ready to move ${entry.name}")
    }

    fun clearClipboard() = updateState { it.copy(clipboard = null) }

    fun pasteClipboard() {
        val conn = connProvider() ?: return
        val clip = currentState().clipboard ?: return
        val destDir = currentState().currentPath.ifBlank { return }
        scope.launch {
            val res = if (clip.isCut) client.move(conn, clip.path, destDir) else client.copy(conn, clip.path, destDir)
            res.onSuccess {
                updateState { it.copy(clipboard = null) }
                onBanner(if (clip.isCut) "Moved ${clip.name}" else "Pasted ${clip.name}")
                openDir(destDir)
            }.onFailure { err -> onBanner(err.message ?: "Paste failed") }
        }
    }

    fun deleteEntry(entry: FsEntry) {
        if (entry.isProtected) { onBanner("Protected system item cannot be deleted"); return }
        val conn = connProvider() ?: return
        scope.launch {
            client.delete(conn, entry.path, confirmRecursive = entry.isDir)
                .onSuccess { onBanner("Deleted ${entry.name}"); refresh() }
                .onFailure { err -> onBanner(err.message ?: "Delete failed") }
        }
    }

    fun openPreview(entry: FsEntry) {
        if (entry.isDir) return
        val conn = connProvider() ?: return
        scope.launch {
            updateState { it.copy(previewLoading = true, previewError = null, activePreview = null) }
            client.preview(conn, entry.path)
                .onSuccess { prev -> updateState { it.copy(previewLoading = false, activePreview = prev) } }
                .onFailure { err -> updateState { it.copy(previewLoading = false, previewError = err.message ?: "Preview failed") } }
        }
    }

    fun closePreview() = updateState { it.copy(previewLoading = false, previewError = null, activePreview = null) }

    fun openOnPc(entry: FsEntry) {
        val conn = connProvider() ?: return
        scope.launch {
            client.openOnPc(conn, entry.path)
                .onSuccess { onBanner("Opened ${entry.name} on PC") }
                .onFailure { err -> onBanner(err.message ?: "Failed to open on PC") }
        }
    }

    suspend fun resolveShortcutDir(conn: HostConnection, presetName: String): String {
        val trimmedPreset = presetName.trim()
        if (trimmedPreset.isEmpty()) return ""
        val st = currentState()
        val cachedRoots = st.roots
        if (trimmedPreset.endsWith(":\\") || trimmedPreset.contains("\\") || trimmedPreset.contains("/")) {
            return if (isProtectedSystemPathHint(trimmedPreset)) defaultDrivePath(cachedRoots) else trimmedPreset
        }
        val roots = cachedRoots ?: client.getRoots(conn).getOrNull()?.also { r ->
            updateState { it.copy(roots = r) }
        }
        if (roots == null) return ""
        val match = roots.shortcuts
            .find { it.name.equals(trimmedPreset, ignoreCase = true) }
            ?.path
            ?.trim()
        if (!match.isNullOrBlank() && !isProtectedSystemPathHint(match)) return match
        val homeClean = roots.home.trim().replace('/', '\\').trimEnd('\\')
        val isDriveRootOnly = homeClean.length == 2 && homeClean[1] == ':'
        return when {
            trimmedPreset.equals("Home", ignoreCase = true) -> defaultInitialPath(roots)
            homeClean.isNotBlank() && !isDriveRootOnly && !isProtectedSystemPathHint(homeClean) ->
                "$homeClean\\$trimmedPreset"
            else -> defaultDrivePath(roots)
        }
    }

    suspend fun fetchPickerRoots(): Result<FsRoots> =
        connProvider()?.let { client.getRoots(it) } ?: Result.failure(IllegalStateException("Disconnected"))

    suspend fun fetchPickerDir(path: String): Result<FsListing> =
        connProvider()?.let { client.listDir(it, path, includeHidden = false) } ?: Result.failure(IllegalStateException("Disconnected"))

    suspend fun createPickerDir(parent: String, name: String): Result<Unit> =
        connProvider()?.let { client.mkdir(it, parent, name) } ?: Result.failure(IllegalStateException("Disconnected"))
}

internal fun isProtectedSystemPathHint(path: String): Boolean {
    val norm = path.trim().replace('/', '\\').lowercase(Locale.US)
    if (norm.isEmpty()) return false
    return norm.contains("system32\\config") ||
        norm.contains("systemprofile") ||
        norm == "\\windows" ||
        norm.contains("\\windows\\") ||
        norm.endsWith(":\\windows")
}

internal fun defaultInitialPath(roots: FsRoots?): String {
    val home = roots?.home?.trim().orEmpty()
    if (home.isNotBlank() && !isProtectedSystemPathHint(home)) return home
    return defaultDrivePath(roots)
}

internal fun defaultDrivePath(roots: FsRoots?): String {
    val drives = roots?.drives.orEmpty()
    val cDrive = drives.firstOrNull { d ->
        val p = d.path.trim().replace('/', '\\')
        p.equals("C:\\", ignoreCase = true) ||
            p.equals("C:", ignoreCase = true) ||
            d.name.trim().equals("C:", ignoreCase = true)
    }
    if (cDrive != null) return cDrive.path.ifBlank { "C:\\" }
    val firstDrive = drives.firstOrNull { it.path.isNotBlank() }?.path
    if (!firstDrive.isNullOrBlank()) return firstDrive
    return "C:\\"
}

internal fun isRecoverablePathError(err: Throwable): Boolean {
    if (err is FileApiException) {
        return err.httpCode == 403 || err.httpCode == 404
    }
    val lower = err.message.orEmpty().lowercase(Locale.US)
    return lower.contains("protected") ||
        lower.contains("blocked") ||
        lower.contains("access denied") ||
        lower.contains("not found")
}

private fun normalizeWinPath(path: String): String {
    val clean = path.trim().replace('/', '\\')
    if (clean.length == 2 && clean[0].isLetter() && clean[1] == ':') return "${clean.uppercase(Locale.US)}\\"
    if (clean.length == 3 && clean[0].isLetter() && clean[1] == ':' && clean[2] == '\\') return clean.uppercase(Locale.US)
    return clean.trimEnd('\\').uppercase(Locale.US)
}

internal fun sameWinPath(a: String, b: String): Boolean =
    a.isNotBlank() && b.isNotBlank() && normalizeWinPath(a) == normalizeWinPath(b)

internal fun filterAndSortEntries(raw: List<FsEntry>, query: String, sortBy: FileSortBy, ascending: Boolean): List<FsEntry> {
    val q = query.trim()
    val filtered = if (q.isEmpty()) raw else raw.filter {
        it.name.contains(q, ignoreCase = true) || it.extension.contains(q, ignoreCase = true)
    }
    val dirs = filtered.filter { it.isDir }
    val files = filtered.filterNot { it.isDir }
    val cmp = Comparator<FsEntry> { a, b ->
        val rawCmp = when (sortBy) {
            FileSortBy.NAME -> a.name.lowercase().compareTo(b.name.lowercase())
            FileSortBy.MODIFIED -> a.modifiedMs.compareTo(b.modifiedMs)
            FileSortBy.SIZE -> a.size.compareTo(b.size)
            FileSortBy.TYPE -> a.extension.lowercase().compareTo(b.extension.lowercase())
                .let { if (it != 0) it else a.name.lowercase().compareTo(b.name.lowercase()) }
        }
        if (ascending) rawCmp else -rawCmp
    }
    return dirs.sortedWith(cmp) + files.sortedWith(cmp)
}

internal fun parseWindowsBreadcrumbs(path: String): List<Pair<String, String>> {
    val clean = path.trim().replace('/', '\\')
    if (clean.isEmpty()) return emptyList()
    val norm = if (clean.length > 3) clean.trimEnd('\\') else clean
    val parts = norm.split('\\').filter { it.isNotEmpty() }
    if (parts.isEmpty()) return emptyList()
    val result = ArrayList<Pair<String, String>>(parts.size)
    var acc = if (parts[0].endsWith(':')) "${parts[0]}\\" else parts[0]
    result.add(parts[0] to acc)
    for (i in 1 until parts.size) {
        acc = if (acc.endsWith('\\')) "$acc${parts[i]}" else "$acc\\${parts[i]}"
        result.add(parts[i] to acc)
    }
    return result
}

internal fun formatFileSize(bytes: Long): String = when {
    bytes < 1024L -> "$bytes B"
    bytes < 1024L * 1024L -> "${"%.1f".format(Locale.US, bytes / 1024.0)} KB"
    bytes < 1024L * 1024L * 1024L -> "${"%.1f".format(Locale.US, bytes / (1024.0 * 1024.0))} MB"
    else -> "${"%.2f".format(Locale.US, bytes / (1024.0 * 1024.0 * 1024.0))} GB"
}

private val FILE_TIME_FORMATTER: DateTimeFormatter =
    DateTimeFormatter.ofPattern("MMM d, HH:mm", Locale.US)

internal fun formatModifiedTime(ms: Long): String {
    if (ms <= 0L) return ""
    val diff = System.currentTimeMillis() - ms
    return when {
        diff in 0L..59_999L -> "Just now"
        diff in 60_000L..3_599_999L -> "${diff / 60_000L}m ago"
        diff in 3_600_000L..86_399_999L -> "${diff / 3_600_000L}h ago"
        else -> Instant.ofEpochMilli(ms).atZone(ZoneId.systemDefault()).format(FILE_TIME_FORMATTER)
    }
}
