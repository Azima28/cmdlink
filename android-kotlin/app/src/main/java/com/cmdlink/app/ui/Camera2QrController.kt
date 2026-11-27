package com.cmdlink.app.ui

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.ImageFormat
import android.graphics.SurfaceTexture
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CaptureRequest
import android.media.Image
import android.media.ImageReader
import android.os.Handler
import android.os.HandlerThread
import android.util.Size
import android.view.Surface
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.abs

internal class Camera2QrController(
    private val context: Context,
    private val onDecoded: (String) -> Unit,
    private val onError: (String) -> Unit,
    private val onPreviewReady: (bufW: Int, bufH: Int, sensorOrient: Int) -> Unit = { _, _, _ -> }
) {
    private val mainHandler = Handler(context.mainLooper)
    private var bgThread: HandlerThread? = null
    private var bgHandler: Handler? = null
    private var cameraDevice: CameraDevice? = null
    private var captureSession: CameraCaptureSession? = null
    private var imageReader: ImageReader? = null
    private var previewSurface: Surface? = null
    private val released = AtomicBoolean(false)
    private val decodedOnce = AtomicBoolean(false)
    private val qrReader = QRCodeReader()
    private val hints = mapOf(
        DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE),
        DecodeHintType.TRY_HARDER to true
    )
    private var lastScanMs = 0L

    @SuppressLint("MissingPermission")
    fun start(surfaceTexture: SurfaceTexture) {
        release()
        released.set(false)
        decodedOnce.set(false)
        try {
            val manager = context.getSystemService(Context.CAMERA_SERVICE) as CameraManager
            val cameraId = pickCameraId(manager)
            if (cameraId == null) {
                mainHandler.post { onError("No camera found on this device. Use Paste Pair Link instead.") }
                return
            }
            val chars = manager.getCameraCharacteristics(cameraId)
            val sensorOrient = chars.get(CameraCharacteristics.SENSOR_ORIENTATION) ?: 90
            val map = chars.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)
            val previewSize = chooseSize(map?.getOutputSizes(SurfaceTexture::class.java), 1280, 720)
            val analysisSize = chooseSize(map?.getOutputSizes(ImageFormat.YUV_420_888), 800, 600)

            val thread = HandlerThread("CmdLinkQrCam").apply { start() }
            val handler = Handler(thread.looper)
            bgThread = thread
            bgHandler = handler

            surfaceTexture.setDefaultBufferSize(previewSize.width, previewSize.height)
            mainHandler.post { if (!released.get()) onPreviewReady(previewSize.width, previewSize.height, sensorOrient) }
            val surf = Surface(surfaceTexture)
            previewSurface = surf
            val reader = ImageReader.newInstance(analysisSize.width, analysisSize.height, ImageFormat.YUV_420_888, 2)
            reader.setOnImageAvailableListener({ r ->
                val img = try { r.acquireLatestImage() } catch (_: Exception) { null } ?: return@setOnImageAvailableListener
                try {
                    val now = System.currentTimeMillis()
                    if (!released.get() && !decodedOnce.get() && now - lastScanMs >= 160L) {
                        lastScanMs = now
                        decodeYuvFrame(img)?.let { text ->
                            if (!released.get() && decodedOnce.compareAndSet(false, true)) {
                                mainHandler.post { onDecoded(text) }
                            }
                        }
                    }
                } finally {
                    img.close()
                }
            }, handler)
            imageReader = reader

            manager.openCamera(cameraId, object : CameraDevice.StateCallback() {
                override fun onOpened(cam: CameraDevice) {
                    if (released.get()) {
                        try { cam.close() } catch (_: Exception) {}
                        return
                    }
                    cameraDevice = cam
                    createSession(cam, surf, reader.surface, handler)
                }

                override fun onDisconnected(cam: CameraDevice) {
                    try { cam.close() } catch (_: Exception) {}
                    if (cameraDevice === cam) cameraDevice = null
                }

                override fun onError(cam: CameraDevice, error: Int) {
                    try { cam.close() } catch (_: Exception) {}
                    if (cameraDevice === cam) cameraDevice = null
                    if (!released.get()) mainHandler.post { onError("Camera failed to open (error $error). Use Paste Pair Link.") }
                }
            }, handler)
        } catch (e: Exception) {
            if (!released.get()) mainHandler.post { onError("Camera error: ${e.message ?: "unavailable"}") }
        }
    }

    @Suppress("DEPRECATION")
    private fun createSession(
        cam: CameraDevice,
        previewSurface: Surface,
        readerSurface: Surface,
        handler: Handler
    ) {
        if (released.get() || !previewSurface.isValid || !readerSurface.isValid) return
        try {
            val reqBuilder = cam.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW).apply {
                addTarget(previewSurface)
                addTarget(readerSurface)
                set(CaptureRequest.CONTROL_AF_MODE, CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE)
            }
            cam.createCaptureSession(
                listOf(previewSurface, readerSurface),
                object : CameraCaptureSession.StateCallback() {
                    override fun onConfigured(session: CameraCaptureSession) {
                        if (released.get()) {
                            try { session.close() } catch (_: Exception) {}
                            return
                        }
                        captureSession = session
                        try {
                            session.setRepeatingRequest(reqBuilder.build(), null, handler)
                        } catch (_: Exception) {
                        }
                    }

                    override fun onConfigureFailed(session: CameraCaptureSession) {
                        if (!released.get()) mainHandler.post { onError("Could not start camera preview.") }
                    }
                },
                handler
            )
        } catch (e: Exception) {
            if (!released.get()) mainHandler.post { onError("Camera session error: ${e.message ?: "failed"}") }
        }
    }

    private fun decodeYuvFrame(img: Image): String? {
        val plane = img.planes[0]
        val w = img.width
        val h = img.height
        val rowStride = plane.rowStride
        val pixelStride = plane.pixelStride
        val buf = plane.buffer
        buf.rewind()
        val yBytes = ByteArray(w * h)
        if (pixelStride == 1 && rowStride == w && buf.remaining() >= w * h) {
            buf.get(yBytes)
        } else {
            val row = ByteArray(rowStride)
            for (r in 0 until h) {
                val toRead = minOf(rowStride, buf.remaining())
                if (toRead <= 0) break
                buf.get(row, 0, toRead)
                if (pixelStride == 1) {
                    System.arraycopy(row, 0, yBytes, r * w, minOf(w, toRead))
                } else {
                    for (c in 0 until w) {
                        val idx = c * pixelStride
                        if (idx < toRead) yBytes[r * w + c] = row[idx]
                    }
                }
            }
        }
        val source = PlanarYUVLuminanceSource(yBytes, w, h, 0, 0, w, h, false)
        return try {
            qrReader.decode(BinaryBitmap(HybridBinarizer(source)), hints).text
        } catch (_: Exception) {
            null
        } finally {
            qrReader.reset()
        }
    }

    private fun pickCameraId(manager: CameraManager): String? {
        val ids = manager.cameraIdList
        for (id in ids) {
            val facing = manager.getCameraCharacteristics(id).get(CameraCharacteristics.LENS_FACING)
            if (facing == CameraCharacteristics.LENS_FACING_BACK) return id
        }
        return ids.firstOrNull()
    }

    private fun chooseSize(sizes: Array<Size>?, targetW: Int, targetH: Int): Size {
        if (sizes.isNullOrEmpty()) return Size(640, 480)
        return sizes.minByOrNull { abs(it.width - targetW) + abs(it.height - targetH) } ?: Size(640, 480)
    }

    fun release() {
        released.set(true)
        try { captureSession?.close() } catch (_: Exception) {}
        try { cameraDevice?.close() } catch (_: Exception) {}
        try { imageReader?.close() } catch (_: Exception) {}
        try { previewSurface?.release() } catch (_: Exception) {}
        captureSession = null
        cameraDevice = null
        imageReader = null
        previewSurface = null
        bgThread?.quitSafely()
        bgThread = null
        bgHandler = null
    }
}
