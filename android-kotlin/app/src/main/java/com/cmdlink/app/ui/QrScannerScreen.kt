package com.cmdlink.app.ui

import android.Manifest
import android.content.pm.PackageManager
import android.graphics.Matrix
import android.graphics.SurfaceTexture
import android.view.TextureView
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat

@Composable
fun QrScannerScreen(
    onQrScanned: (String) -> Unit,
    onPasteLink: () -> Unit,
    onBack: () -> Unit
) {
    val wb = LocalWorkbench.current
    val context = LocalContext.current
    val haptic = LocalHapticFeedback.current

    var hasPermission by remember {
        mutableStateOf(
            ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) ==
                PackageManager.PERMISSION_GRANTED
        )
    }
    var cameraError by remember { mutableStateOf<String?>(null) }

    val permissionLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.RequestPermission()
    ) { granted ->
        hasPermission = granted
    }

    LaunchedEffect(Unit) {
        if (!hasPermission) {
            permissionLauncher.launch(Manifest.permission.CAMERA)
        }
    }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(Color(0xFF0A0D12))
    ) {
        if (hasPermission && cameraError == null) {
            Camera2QrPreview(
                onDecoded = { text ->
                    haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                    onQrScanned(text)
                },
                onError = { err -> cameraError = err }
            )
            QrViewfinderOverlay(accent = wb.accent)
        } else {
            Column(
                modifier = Modifier
                    .align(Alignment.Center)
                    .padding(horizontal = 28.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(12.dp)
            ) {
                Text(
                    text = if (cameraError != null) "Camera unavailable" else "Camera permission required",
                    color = Color(0xFFF0F4F8),
                    fontSize = 18.sp,
                    fontWeight = FontWeight.SemiBold
                )
                Text(
                    text = cameraError ?: "Allow camera access to scan the QR code shown by cmdlink.exe on your laptop.",
                    color = Color(0xFF9DA7B3),
                    fontSize = 13.sp,
                    textAlign = TextAlign.Center,
                    lineHeight = 19.sp
                )
                if (!hasPermission) {
                    Button(
                        onClick = { permissionLauncher.launch(Manifest.permission.CAMERA) },
                        shape = RoundedCornerShape(6.dp),
                        colors = ButtonDefaults.buttonColors(
                            containerColor = wb.accent,
                            contentColor = wb.onAccent
                        ),
                        modifier = Modifier.height(46.dp)
                    ) {
                        Text("Allow Camera", fontWeight = FontWeight.SemiBold)
                    }
                }
            }
        }

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .statusBarsPadding()
                .padding(horizontal = 12.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically
        ) {
            IconButton(
                onClick = onBack,
                modifier = Modifier
                    .size(44.dp)
                    .clip(RoundedCornerShape(8.dp))
                    .background(Color(0xAA11151C))
            ) {
                Icon(
                    imageVector = CmdIcons.Back,
                    contentDescription = "Back",
                    tint = Color(0xFFF0F4F8)
                )
            }
            Spacer(Modifier.width(12.dp))
            Column {
                Text(
                    text = "Scan Laptop QR",
                    color = Color(0xFFF0F4F8),
                    fontSize = 17.sp,
                    fontWeight = FontWeight.SemiBold
                )
                Text(
                    text = "Point at the QR code on cmdlink.exe",
                    color = Color(0xFFB4BDC9),
                    fontSize = 12.sp
                )
            }
        }

        Column(
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .fillMaxWidth()
                .navigationBarsPadding()
                .padding(horizontal = 24.dp, vertical = 22.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(10.dp)
        ) {
            Box(
                modifier = Modifier
                    .clip(RoundedCornerShape(6.dp))
                    .background(Color(0xB80A0D12))
                    .padding(horizontal = 12.dp, vertical = 5.dp)
            ) {
                Text(
                    text = "Auto-fills Iroh P2P, Wi-Fi IP, Tailscale, and PIN",
                    color = Color(0xFFF0F4F8),
                    fontSize = 12.sp
                )
            }
            OutlinedButton(
                onClick = onPasteLink,
                shape = RoundedCornerShape(8.dp),
                border = BorderStroke(1.dp, Color(0xFF3A4556)),
                colors = ButtonDefaults.outlinedButtonColors(
                    containerColor = Color(0xCC141A24),
                    contentColor = Color(0xFFF0F4F8)
                ),
                modifier = Modifier
                    .fillMaxWidth()
                    .height(48.dp)
            ) {
                Icon(
                    imageVector = CmdIcons.LinkPaste,
                    contentDescription = null,
                    tint = wb.accent,
                    modifier = Modifier.size(17.dp)
                )
                Spacer(Modifier.width(8.dp))
                Text("Paste Pair Link from Clipboard", fontSize = 14.sp, fontWeight = FontWeight.Medium)
            }
        }
    }
}

@Composable
private fun QrViewfinderOverlay(accent: Color) {
    Canvas(
        modifier = Modifier
            .fillMaxSize()
            .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
    ) {
        val boxSize = (size.minDimension * 0.66f).coerceIn(220.dp.toPx(), 300.dp.toPx())
        val left = (size.width - boxSize) / 2f
        val top = (size.height - boxSize) / 2f - 20.dp.toPx()
        val rect = Rect(left, top, left + boxSize, top + boxSize)

        drawRect(color = Color(0x99080B10))
        drawRoundRect(
            color = Color.Transparent,
            topLeft = rect.topLeft,
            size = rect.size,
            cornerRadius = CornerRadius(14.dp.toPx()),
            blendMode = BlendMode.Clear
        )

        val corner = 26.dp.toPx()
        val stroke = 3.5.dp.toPx()
        drawLine(accent, Offset(rect.left, rect.top + corner), Offset(rect.left, rect.top), stroke, StrokeCap.Round)
        drawLine(accent, Offset(rect.left, rect.top), Offset(rect.left + corner, rect.top), stroke, StrokeCap.Round)
        drawLine(accent, Offset(rect.right - corner, rect.top), Offset(rect.right, rect.top), stroke, StrokeCap.Round)
        drawLine(accent, Offset(rect.right, rect.top), Offset(rect.right, rect.top + corner), stroke, StrokeCap.Round)
        drawLine(accent, Offset(rect.left, rect.bottom - corner), Offset(rect.left, rect.bottom), stroke, StrokeCap.Round)
        drawLine(accent, Offset(rect.left, rect.bottom), Offset(rect.left + corner, rect.bottom), stroke, StrokeCap.Round)
        drawLine(accent, Offset(rect.right - corner, rect.bottom), Offset(rect.right, rect.bottom), stroke, StrokeCap.Round)
        drawLine(accent, Offset(rect.right, rect.bottom), Offset(rect.right, rect.bottom - corner), stroke, StrokeCap.Round)
    }
}

@Composable
private fun Camera2QrPreview(
    onDecoded: (String) -> Unit,
    onError: (String) -> Unit
) {
    val context = LocalContext.current
    var textureRef by remember { mutableStateOf<TextureView?>(null) }
    var previewParams by remember { mutableStateOf<Triple<Int, Int, Int>?>(null) }
    val holder = remember {
        Camera2QrController(
            context = context,
            onDecoded = onDecoded,
            onError = onError,
            onPreviewReady = { w, h, orient -> previewParams = Triple(w, h, orient) }
        )
    }

    DisposableEffect(Unit) {
        onDispose { holder.release() }
    }

    LaunchedEffect(textureRef, previewParams) {
        val tv = textureRef ?: return@LaunchedEffect
        val (bw, bh, orient) = previewParams ?: return@LaunchedEffect
        applyQrPreviewMatrix(tv, bw, bh, orient)
    }

    AndroidView(
        factory = { ctx ->
            TextureView(ctx).apply {
                textureRef = this
                surfaceTextureListener = object : TextureView.SurfaceTextureListener {
                    override fun onSurfaceTextureAvailable(st: SurfaceTexture, w: Int, h: Int) {
                        holder.start(st)
                        previewParams?.let { (bw, bh, orient) -> applyQrPreviewMatrix(this@apply, bw, bh, orient) }
                    }

                    override fun onSurfaceTextureSizeChanged(st: SurfaceTexture, w: Int, h: Int) {
                        previewParams?.let { (bw, bh, orient) -> applyQrPreviewMatrix(this@apply, bw, bh, orient) }
                    }
                    override fun onSurfaceTextureDestroyed(st: SurfaceTexture): Boolean {
                        holder.release()
                        return true
                    }

                    override fun onSurfaceTextureUpdated(st: SurfaceTexture) {}
                }
            }
        },
        modifier = Modifier.fillMaxSize()
    )
}

private fun applyQrPreviewMatrix(tv: TextureView, bufW: Int, bufH: Int, sensorOrient: Int) {
    val vw = tv.width.toFloat()
    val vh = tv.height.toFloat()
    if (vw <= 0f || vh <= 0f || bufW <= 0 || bufH <= 0) return
    val swapped = (vh > vw && (sensorOrient == 90 || sensorOrient == 270)) ||
        (vw > vh && (sensorOrient == 0 || sensorOrient == 180))
    val effW = if (swapped && bufW > bufH) bufH.toFloat() else bufW.toFloat()
    val effH = if (swapped && bufW > bufH) bufW.toFloat() else bufH.toFloat()
    val bufAspect = effW / effH
    val viewAspect = vw / vh
    val sx = if (viewAspect > bufAspect) 1f else bufAspect / viewAspect
    val sy = if (viewAspect > bufAspect) viewAspect / bufAspect else 1f
    tv.setTransform(Matrix().apply { setScale(sx, sy, vw * 0.5f, vh * 0.5f) })
}
