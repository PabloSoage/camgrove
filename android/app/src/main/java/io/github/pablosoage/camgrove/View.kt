package io.github.pablosoage.camgrove

import android.Manifest
import android.annotation.SuppressLint
import android.content.ContentValues
import android.content.Context
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.os.Environment
import android.provider.MediaStore
import android.view.Surface
import androidx.annotation.RequiresPermission
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import org.json.JSONObject
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter
import kotlin.concurrent.thread

/** A view of a camera, of now or of a recording. After [close] it does nothing. */
class View(camera: String, times: String?, main: Boolean, surface: Surface?, sound: Boolean, second: Boolean = false) {
    private var view = Native.open(camera, times, main, second, surface, sound)

    @Synchronized
    private fun <T> with(other: T, what: (Long) -> T): T = if (view == 0L) other else what(view)

    fun state(): Playing? = with(null) { Native.state(it) }?.let { runCatching { Playing.parse(JSONObject(it)) }.getOrNull() }
    fun sound(on: Boolean) = with(Unit) { Native.sound(it, on) }
    fun pause(on: Boolean) = with(Unit) { Native.pause(it, on) }
    fun speed(percent: Int) = with(Unit) { Native.speed(it, percent) }
    fun save(fd: Int): Boolean = with(false) { Native.save(it, fd) }

    @Synchronized
    fun close() {
        if (view != 0L) Native.close(view)
        view = 0
    }
}

/** Only the sound of a camera, also with the screen off. */
object Listening {
    var camera by mutableStateOf<String?>(null)
        private set
    private var view: View? = null

    fun start(context: Context, id: String) {
        view?.close()
        view = View(id, null, main = false, surface = null, sound = true)
        camera = id
        AlertService.update(context)
    }

    fun stop() {
        view?.close()
        view = null
        camera = null
    }
}

/** Talking through a camera: what the microphone hears goes there until [end]. */
class Talk @RequiresPermission(Manifest.permission.RECORD_AUDIO) constructor(camera: String, onEnd: (Boolean) -> Unit) {
    @Volatile private var going = true

    init {
        thread(name = "camgrove-talk") {
            val talk = Native.talk(camera)
            val good = talk != 0L && runCatching { record(talk) }.getOrDefault(false)
            Native.hangUp(talk)
            onEnd(good)
        }
    }

    @SuppressLint("MissingPermission")
    private fun record(talk: Long): Boolean {
        val rate = Native.talkRate(talk)
        val format = AudioFormat.ENCODING_PCM_16BIT
        val least = AudioRecord.getMinBufferSize(rate, AudioFormat.CHANNEL_IN_MONO, format)
        // The source of the calls takes out the echo of the loudspeaker.
        val source = MediaRecorder.AudioSource.VOICE_COMMUNICATION
        val microphone = AudioRecord(source, rate, AudioFormat.CHANNEL_IN_MONO, format, maxOf(least, rate / 5))
        try {
            microphone.startRecording()
            val some = ShortArray(rate / 50)
            while (going) {
                val read = microphone.read(some, 0, some.size)
                if (read < 0 || !Native.say(talk, some, read)) return false
            }
        } finally {
            microphone.release()
        }
        return true
    }

    fun end() {
        going = false
    }
}

/** Files that the user sees in the gallery. */
object Gallery {
    private fun name(camera: String) = Home.info.name(camera).replace(Regex("[^\\p{L}\\p{N} _-]"), "_") + " " +
        LocalDateTime.now().format(DateTimeFormatter.ofPattern("yyyy-MM-dd HH.mm.ss"))

    private fun values(camera: String, video: Boolean) = ContentValues().apply {
        val folder = if (video) Environment.DIRECTORY_MOVIES else Environment.DIRECTORY_PICTURES
        put(MediaStore.MediaColumns.DISPLAY_NAME, name(camera) + if (video) ".mp4" else ".jpg")
        put(MediaStore.MediaColumns.MIME_TYPE, if (video) "video/mp4" else "image/jpeg")
        put(MediaStore.MediaColumns.RELATIVE_PATH, "$folder/Camgrove")
        put(MediaStore.MediaColumns.IS_PENDING, 1)
    }

    fun photo(context: Context, camera: String, jpeg: ByteArray): Boolean = runCatching {
        val all = context.contentResolver
        val uri = all.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values(camera, false))!!
        all.openOutputStream(uri)!!.use { it.write(jpeg) }
        all.update(uri, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null) == 1
    }.getOrDefault(false)

    /** A video that is being written. [write] gets a descriptor that it has to close, and says if it went well. */
    class Video(private val context: Context, camera: String) {
        private val all = context.contentResolver
        private val uri = all.insert(MediaStore.Video.Media.EXTERNAL_CONTENT_URI, values(camera, true))

        fun descriptor(): Int = uri?.let { all.openFileDescriptor(it, "w")?.detachFd() } ?: -1

        /** If it did not go well, nothing is left. */
        fun end(good: Boolean): Boolean {
            val uri = uri ?: return false
            if (!good) {
                all.delete(uri, null, null)
                return false
            }
            val done = ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }
            return all.update(uri, done, null, null) == 1
        }
    }
}
