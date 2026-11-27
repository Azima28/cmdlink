package com.cmdlink.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.cmdlink.app.data.TransferDirection
import com.cmdlink.app.data.TransferStatus
import com.cmdlink.app.data.TransferTask
import com.cmdlink.app.data.TransferUiState

@Composable
internal fun FileTransferTray(
    transferState: TransferUiState,
    onToggleExpand: () -> Unit,
    onCancelTask: (String) -> Unit,
    onRetryTask: (String) -> Unit,
    onDismissTask: (String) -> Unit,
    onClearFinished: () -> Unit,
    modifier: Modifier = Modifier
) {
    if (transferState.tasks.isEmpty()) return
    val wb = LocalWorkbench.current
    val active = transferState.activeCount
    val failed = transferState.failedCount
    val title = when {
        active > 0 -> "Transferring $active ${if (active == 1) "file" else "files"}"
        failed > 0 -> "$failed ${if (failed == 1) "transfer" else "transfers"} failed"
        else -> "${transferState.completedCount} ${if (transferState.completedCount == 1) "transfer" else "transfers"} complete"
    }
    val knownActive = transferState.tasks.filter { it.status == TransferStatus.ACTIVE && it.totalBytes > 0L }
    val avgFraction = if (knownActive.isNotEmpty()) knownActive.map { it.progressFraction }.average().toFloat().coerceIn(0f, 1f) else -1f

    Column(modifier = modifier.fillMaxWidth().background(wb.surface)) {
        HorizontalDivider(thickness = 1.dp, color = wb.border)
        Row(
            modifier = Modifier.fillMaxWidth().heightIn(min = 44.dp).clickable(onClick = onToggleExpand).padding(start = 12.dp, end = 4.dp),
            verticalAlignment = Alignment.CenterVertically
        ) {
            val topDir = transferState.tasks.firstOrNull()?.direction
            Icon(
                imageVector = if (topDir == TransferDirection.DOWNLOAD) CmdIcons.Download else CmdIcons.Upload,
                contentDescription = null,
                tint = when { failed > 0 && active == 0 -> wb.danger; active > 0 -> wb.accentText; else -> wb.liveText },
                modifier = Modifier.size(16.dp)
            )
            Spacer(Modifier.width(8.dp))
            Text(title, color = wb.inkPrimary, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
            if (active == 0) {
                Box(modifier = Modifier.height(36.dp).clip(RoundedCornerShape(6.dp)).clickable(onClick = onClearFinished).padding(horizontal = 8.dp), contentAlignment = Alignment.Center) {
                    Text("Clear", color = wb.accentText, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
                }
            }
            IconButton(onClick = onToggleExpand, modifier = Modifier.size(44.dp)) {
                Icon(CmdIcons.ChevronDown, if (transferState.trayExpanded) "Collapse transfers" else "Expand transfers", tint = wb.inkSecondary, modifier = Modifier.size(16.dp))
            }
        }
        if (active > 0) {
            if (avgFraction >= 0f) LinearProgressIndicator(progress = { avgFraction }, modifier = Modifier.fillMaxWidth().height(2.dp), color = wb.accent, trackColor = wb.border)
            else LinearProgressIndicator(modifier = Modifier.fillMaxWidth().height(2.dp), color = wb.accent, trackColor = wb.border)
        }
        if (transferState.trayExpanded) {
            LazyColumn(
                modifier = Modifier.fillMaxWidth().heightIn(max = 200.dp).background(wb.canvas).padding(horizontal = 12.dp, vertical = 6.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp)
            ) {
                items(transferState.tasks, key = { it.id }) { task ->
                    TransferTaskRow(task, { onCancelTask(task.id) }, { onRetryTask(task.id) }, { onDismissTask(task.id) })
                }
            }
        }
    }
}

@Composable
private fun TransferTaskRow(task: TransferTask, onCancel: () -> Unit, onRetry: () -> Unit, onDismiss: () -> Unit) {
    val wb = LocalWorkbench.current
    val statusColor = when (task.status) {
        TransferStatus.COMPLETED -> wb.liveText; TransferStatus.FAILED -> wb.danger
        TransferStatus.ACTIVE -> wb.accentText; else -> wb.inkSecondary
    }
    val subText = when (task.status) {
        TransferStatus.QUEUED -> "Queued"
        TransferStatus.ACTIVE -> buildString {
            append(formatFileSize(task.bytesTransferred))
            if (task.totalBytes > 0L) append(" / ${formatFileSize(task.totalBytes)} (${task.progressPercent}%)")
            if (task.speedBytesPerSec > 0L) append(" - ${formatFileSize(task.speedBytesPerSec)}/s")
        }
        TransferStatus.COMPLETED -> formatFileSize(task.bytesTransferred.coerceAtLeast(0L)) +
            if (task.savedLocation.isNotBlank()) " - Saved to ${task.savedLocation}" else " - Complete"
        TransferStatus.FAILED -> task.error ?: "Transfer failed"
        TransferStatus.CANCELLED -> "Cancelled"
    }
    Row(
        modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp)).background(wb.surface)
            .border(1.dp, wb.border, RoundedCornerShape(8.dp)).padding(start = 10.dp, top = 6.dp, bottom = 6.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        Icon(if (task.direction == TransferDirection.DOWNLOAD) CmdIcons.Download else CmdIcons.Upload, null, tint = statusColor, modifier = Modifier.size(16.dp))
        Spacer(Modifier.width(8.dp))
        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
            Text(task.fileName, color = wb.inkPrimary, fontSize = 12.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(subText, color = if (task.status == TransferStatus.FAILED) wb.danger else wb.inkSecondary, fontFamily = FontFamily.Monospace, fontSize = 10.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (task.status == TransferStatus.ACTIVE) {
                if (task.totalBytes > 0L) LinearProgressIndicator(progress = { task.progressFraction }, modifier = Modifier.fillMaxWidth().height(3.dp).clip(RoundedCornerShape(2.dp)), color = wb.accent, trackColor = wb.border)
                else LinearProgressIndicator(modifier = Modifier.fillMaxWidth().height(3.dp).clip(RoundedCornerShape(2.dp)), color = wb.accent, trackColor = wb.border)
            }
        }
        if (task.status == TransferStatus.FAILED) {
            IconButton(onClick = onRetry, modifier = Modifier.size(44.dp)) { Icon(CmdIcons.Refresh, "Retry ${task.fileName}", tint = wb.accentText, modifier = Modifier.size(16.dp)) }
        }
        IconButton(onClick = { if (task.isTerminal) onDismiss() else onCancel() }, modifier = Modifier.size(44.dp)) {
            Icon(CmdIcons.Close, if (task.isTerminal) "Dismiss" else "Cancel transfer", tint = wb.inkSecondary, modifier = Modifier.size(16.dp))
        }
    }
}
