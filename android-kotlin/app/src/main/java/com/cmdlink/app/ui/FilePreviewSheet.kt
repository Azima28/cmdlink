package com.cmdlink.app.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.cmdlink.app.data.FsPreview

@Composable
internal fun FilePreviewSheetContent(
    loading: Boolean,
    error: String?,
    preview: FsPreview?,
    onCopyPath: (String) -> Unit,
    onCopyContent: (String) -> Unit,
    onClose: () -> Unit
) {
    val wb = LocalWorkbench.current
    val lines = remember(preview?.content) {
        preview?.content?.replace("\r\n", "\n")?.split('\n') ?: emptyList()
    }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .navigationBarsPadding()
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp)
    ) {
        when {
            loading -> {
                Box(
                    modifier = Modifier.fillMaxWidth().height(180.dp),
                    contentAlignment = Alignment.Center
                ) {
                    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        CircularProgressIndicator(color = wb.accent, modifier = Modifier.size(26.dp), strokeWidth = 2.5.dp)
                        Text("Loading file preview...", color = wb.inkSecondary, fontSize = 13.sp)
                    }
                }
            }
            error != null -> {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(8.dp))
                        .background(wb.danger.copy(alpha = 0.14f))
                        .border(1.dp, wb.danger.copy(alpha = 0.5f), RoundedCornerShape(8.dp))
                        .padding(14.dp)
                ) {
                    Text(error, color = wb.danger, fontSize = 13.sp)
                }
                OutlinedButton(
                    onClick = onClose,
                    border = BorderStroke(1.dp, wb.borderInteractive),
                    modifier = Modifier.fillMaxWidth().height(44.dp)
                ) { Text("Close", color = wb.inkPrimary) }
            }
            preview != null -> {
                Text(
                    text = preview.name,
                    color = wb.inkPrimary,
                    fontSize = 17.sp,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis
                )
                SelectionContainer {
                    Text(
                        text = preview.path,
                        color = wb.inkSecondary,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 11.sp
                    )
                }

                val meta = buildList {
                    add(formatFileSize(preview.size))
                    val t = formatModifiedTime(preview.modifiedMs)
                    if (t.isNotEmpty()) add(t)
                    if (preview.truncated) add("Truncated at 128 KB")
                }.joinToString("  |  ")
                Text(meta, color = wb.inkSecondary, fontFamily = FontFamily.Monospace, fontSize = 11.sp)

                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton(
                        onClick = { onCopyPath(preview.path) },
                        border = BorderStroke(1.dp, wb.borderInteractive),
                        shape = RoundedCornerShape(6.dp),
                        modifier = Modifier.weight(1f).height(44.dp)
                    ) { Text("Copy Path", color = wb.inkPrimary, fontSize = 13.sp) }

                    if (!preview.isBinary && preview.content.isNotEmpty()) {
                        Button(
                            onClick = { onCopyContent(preview.content) },
                            colors = ButtonDefaults.buttonColors(containerColor = wb.accent, contentColor = wb.onAccent),
                            shape = RoundedCornerShape(6.dp),
                            modifier = Modifier.weight(1f).height(44.dp)
                        ) { Text("Copy Content", fontWeight = FontWeight.SemiBold, fontSize = 13.sp) }
                    }
                }

                if (preview.isBinary) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(8.dp))
                            .background(wb.surfaceAlt)
                            .border(1.dp, wb.border, RoundedCornerShape(8.dp))
                            .padding(16.dp)
                    ) {
                        Text(
                            text = "Binary file (${formatFileSize(preview.size)}). UTF-8 text preview is not available.",
                            color = wb.inkSecondary,
                            fontSize = 13.sp
                        )
                    }
                } else {
                    val hScroll = rememberScrollState()
                    SelectionContainer {
                        LazyColumn(
                            modifier = Modifier
                                .fillMaxWidth()
                                .heightIn(min = 160.dp, max = 380.dp)
                                .clip(RoundedCornerShape(8.dp))
                                .background(wb.terminalBg)
                                .border(1.dp, wb.border, RoundedCornerShape(8.dp))
                                .horizontalScroll(hScroll)
                                .padding(10.dp)
                        ) {
                            itemsIndexed(lines) { idx, line ->
                                Row {
                                    Text(
                                        text = "${idx + 1}".padStart(4),
                                        color = wb.inkSecondary,
                                        fontFamily = FontFamily.Monospace,
                                        fontSize = 11.sp
                                    )
                                    Spacer(Modifier.width(10.dp))
                                    Text(
                                        text = line,
                                        color = wb.inkPrimary,
                                        fontFamily = FontFamily.Monospace,
                                        fontSize = 12.sp,
                                        softWrap = false
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }
        Spacer(Modifier.height(6.dp))
    }
}
