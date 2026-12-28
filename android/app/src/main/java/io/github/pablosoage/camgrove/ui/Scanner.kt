package io.github.pablosoage.camgrove.ui

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.ImageFormat
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.params.OutputConfiguration
import android.hardware.camera2.params.SessionConfiguration
import android.media.ImageReader
import android.net.Uri
import android.os.Handler
import android.os.HandlerThread
import android.util.Size
import android.view.Surface
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.result.contract.ActivityResultContracts.PickVisualMedia
import androidx.compose.foundation.AndroidExternalSurface
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.QrCodeScanner
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import io.github.pablosoage.camgrove.Home
import io.github.pablosoage.camgrove.Native
import io.github.pablosoage.camgrove.R
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Finds the QR of a device or a hub, with the camera of the phone or in a picture. Gives its number or its link. */
@Composable
fun Scanner(found: (String) -> Unit) {
    val context = LocalContext.current
    val give by rememberUpdatedState(found)
    var looking by remember { mutableStateOf(false) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        if (it) looking = true else context.say(R.string.scan_denied)
    }
    val pick = rememberLauncherForActivityResult(PickVisualMedia()) { picture ->
        if (picture != null) {
            Home.scope.launch {
                val text = withContext(Dispatchers.Default) { inPicture(context, picture) }
                if (text == null) context.say(R.string.scan_nothing) else give(text)
            }
        }
    }
    val back = remember { runCatching { Back(context) }.getOrNull() }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        if (back != null) {
            FilledTonalButton({
                when {
                    looking -> looking = false
                    context.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED -> looking = true
                    else -> ask.launch(Manifest.permission.CAMERA)
                }
            }) {
                Icon(Icons.Rounded.QrCodeScanner, null)
                Text(stringResource(if (looking) R.string.cancel else R.string.scan_qr), Modifier.padding(start = 8.dp))
            }
        }
        TextButton({ pick.launch(PickVisualMediaRequest(PickVisualMedia.ImageOnly)) }) {
            Icon(Icons.Rounded.Image, null)
            Text(stringResource(R.string.scan_photo), Modifier.padding(start = 8.dp))
        }
    }
    if (!looking || back == null) return
    Text(stringResource(R.string.scan_about), style = MaterialTheme.typography.bodySmall)
    // The camera is on its side in a phone that stands up.
    val wide = back.size.width.toFloat() / back.size.height
    val screen = LocalConfiguration.current
    AndroidExternalSurface(
        Modifier.fillMaxWidth().aspectRatio(if (screen.screenWidthDp < screen.screenHeightDp) 1 / wide else wide).clip(RoundedCornerShape(16.dp)),
        surfaceSize = IntSize(back.size.width, back.size.height),
    ) {
        onSurface { surface, _, _ ->
            val scan = back.look(context, surface) { text ->
                Home.scope.launch {
                    // What was found after it was left is of no use.
                    if (looking) {
                        looking = false
                        if (text == null) context.say(R.string.problem_unknown) else give(text)
                    }
                }
            }
            try {
                awaitCancellation()
            } finally {
                scan.close()
            }
        }
    }
}

private fun inPicture(context: Context, picture: Uri): String? = runCatching {
    val bytes = context.contentResolver.openInputStream(picture)?.use { it.readBytes() } ?: return null
    // A big photo is read better smaller, and a small code in a big one, bigger.
    listOf(1600, 800, 3200).firstNotNullOfOrNull { size ->
        val b = Home.decode(bytes, size) ?: return null
        val points = IntArray(b.width * b.height)
        b.getPixels(points, 0, b.width, 0, 0, b.width, b.height)
        val light = ByteArray(points.size) {
            val p = points[it]
            // Where nothing is painted it is seen white.
            if (p ushr 24 < 128) -1 else (((p shr 16 and 255) * 3 + (p shr 8 and 255) * 6 + (p and 255)) / 10).toByte()
        }
        Native.findQr(light, b.width, b.height, b.width)
    }
}.getOrNull()

/** The camera at the back of the phone, or the only one it has. */
private class Back(context: Context) {
    private val manager = context.getSystemService(CameraManager::class.java)
    private val id: String
    private val focus: Int?
    val size: Size

    init {
        val all = manager.cameraIdList.associateWith(manager::getCameraCharacteristics)
        val (id, about) = all.entries.firstOrNull { it.value[CameraCharacteristics.LENS_FACING] == CameraCharacteristics.LENS_FACING_BACK }
            ?: all.entries.first()
        this.id = id
        val able = about[CameraCharacteristics.CONTROL_AF_AVAILABLE_MODES] ?: intArrayOf()
        focus = CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE.takeIf { it in able }
        // Enough to read a QR, and little for an old phone.
        size = about[CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP]!!.getOutputSizes(ImageFormat.YUV_420_888)
            .minBy { kotlin.math.abs(it.width * it.height - 1280 * 720) }
    }

    /** Gives what it finds, once, or null if the camera cannot be used. From another thread. */
    @SuppressLint("MissingPermission")
    fun look(context: Context, surface: Surface, found: (String?) -> Unit): AutoCloseable {
        val thread = HandlerThread("scan").apply { start() }
        val handler = Handler(thread.looper)
        val over = AtomicBoolean()
        fun give(text: String?) {
            if (over.compareAndSet(false, true)) found(text)
        }
        val reader = ImageReader.newInstance(size.width, size.height, ImageFormat.YUV_420_888, 2)
        reader.setOnImageAvailableListener({
            it.acquireLatestImage()?.use { image ->
                val plane = image.planes[0]
                val light = ByteArray(plane.buffer.remaining()).also(plane.buffer::get)
                if (!over.get()) Native.findQr(light, image.width, image.height, plane.rowStride)?.let(::give)
            }
        }, handler)
        var camera: CameraDevice? = null
        val session = object : CameraCaptureSession.StateCallback() {
            override fun onConfigured(session: CameraCaptureSession) {
                // It may have been closed meanwhile.
                runCatching {
                    val request = session.device.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW)
                    request.addTarget(surface)
                    request.addTarget(reader.surface)
                    focus?.let { request[CaptureRequest.CONTROL_AF_MODE] = it }
                    session.setRepeatingRequest(request.build(), null, handler)
                }
            }

            override fun onConfigureFailed(session: CameraCaptureSession) = give(null)
        }
        val state = object : CameraDevice.StateCallback() {
            override fun onOpened(device: CameraDevice) {
                camera = device
                val outputs = listOf(surface, reader.surface).map(::OutputConfiguration)
                runCatching {
                    device.createCaptureSession(SessionConfiguration(SessionConfiguration.SESSION_REGULAR, outputs, { handler.post(it) }, session))
                }.onFailure { give(null) }
            }

            override fun onDisconnected(device: CameraDevice) {
                device.close()
                give(null)
            }

            override fun onError(device: CameraDevice, error: Int) = onDisconnected(device)
        }
        runCatching { manager.openCamera(id, state, handler) }.onFailure { give(null) }
        return AutoCloseable {
            over.set(true)
            // In its thread, after what it was doing.
            handler.post {
                camera?.close()
                reader.close()
                thread.quitSafely()
            }
        }
    }
}
