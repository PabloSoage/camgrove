package io.github.pablosoage.camgrove

import android.content.Context
import android.content.SharedPreferences
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.core.content.edit
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlin.concurrent.thread

/** The cameras, for the screens: what was known the last time is there at once, and what is new comes later. */
object Home {
    private const val TAG = "camgrove"
    private lateinit var app: Context
    lateinit var prefs: SharedPreferences
        private set

    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    /** Asking waits in Rust: a few threads apart, that end by themselves. */
    private val waiting = Dispatchers.IO.limitedParallelism(12)
    private val started = CompletableDeferred<Unit>()

    var info by mutableStateOf(Info())
        private set

    /** What is on in each camera. */
    var switches by mutableStateOf<Map<String, Map<String, Boolean>>>(emptyMap())
        private set

    /** What each recorder lets its cameras do, whatever each of them says. */
    var general by mutableStateOf<Map<String, Map<String, Boolean>>>(emptyMap())
        private set
    var alerts by mutableStateOf<List<Alert>>(emptyList())
        private set

    /** The address of the hub in use. */
    var hub by mutableStateOf<String?>(null)
        private set
    var hubProblem by mutableStateOf<String?>(null)
        private set

    /** When the sirens were turned on from here; they stop by themselves. */
    var sirenSince by mutableStateOf<Long?>(null)
        private set

    /** Whether it was already looked at: an empty home is not the same as one that has not come. */
    var known by mutableStateOf(false)
        private set
    val photos = mutableStateMapOf<String, ImageBitmap>()
    private val photoTimes = HashMap<String, Long>()
    private val alertPhotos = object : LinkedHashMap<Long, Bitmap>(16, 0.75f, true) {
        override fun removeEldestEntry(eldest: Map.Entry<Long, Bitmap>) = size > 30
    }

    fun start(context: Context) {
        app = context.applicationContext
        prefs = app.getSharedPreferences("camgrove", Context.MODE_PRIVATE)
        prefs.getString("home", null)?.let { quietly { info = Info.parse(JSONObject(it)) } }
        known = info.cameras.isNotEmpty()
        scope.launch {
            withContext(waiting) {
                Native.start(app.filesDir.path, key())?.let { Log.e(TAG, "it cannot start: $it") }
                hub = Native.hub()
            }
            started.complete(Unit)
            launch { rememberedPhotos() }
            refresh()
        }
        thread(name = "camgrove-news", isDaemon = true) {
            // Until it starts there is no news to wait for.
            while (!started.isCompleted) Thread.sleep(50)
            while (true) Native.news()?.let { quietly { heard(Answer.parse(it)) } }
        }
    }

    suspend fun ask(request: String): Answer {
        started.await()
        return withContext(waiting) {
            runCatching { Answer.parse(Native.ask(request)) }.getOrElse { Answer("problem", "unknown") }
        }
    }

    /** Asks without waiting for the answer, and looks at the home again. */
    fun tell(request: String) {
        scope.launch { ask(request); refresh() }
    }

    suspend fun refresh() {
        val home = ask(request("home"))
        (home.value as? JSONObject)?.takeIf { home.kind == "home" }?.let {
            info = Info.parse(it)
            prefs.edit { putString("home", it.toString()) }
        }
        known = true
        if (home.problem == null) hubProblem = null else if (hub != null) hubProblem = home.problem
        on(ask(request("switches", "all")), "switches")?.let { switches = it }
        on(ask(request("general")), "general")?.let { general = it }
        val last = ask(request("alerts"))
        (last.value as? JSONArray)?.takeIf { last.kind == "alerts" }?.let { alerts = it.objects().map(Alert::parse) }
    }

    private fun on(answer: Answer, kind: String) = (answer.value as? JSONObject)?.takeIf { answer.kind == kind }?.let { all ->
        all.each { id, s -> id to (s as JSONObject).each { k, v -> k to (v as Boolean) }.toMap() }.toMap()
    }

    fun lets(device: String, action: String) = general[device]?.get(action) != false

    /** Leaves something working in some cameras, or not, whatever it takes. Gives those that could not, and why. */
    suspend fun whole(action: String, on: Boolean, to: Target): Map<String, String> {
        val what = JSONObject().put("action", action).put("on", on).put("to", to.json())
        return done(ask(request("whole", what))).also { refresh() }
    }

    /** Does something to many cameras. Gives those that could not, and why. */
    suspend fun act(action: String, on: Boolean, to: Target): Map<String, String> {
        val what = JSONObject().put("action", action).put("on", on).put("to", to.json())
        if (action == Actions.SIREN) sirenSince = if (on) System.currentTimeMillis() else null
        val answer = ask(request("do", what))
        return done(answer).also { if (action in Actions.SWITCHES) refresh() }
    }

    /** Has others look as one does. Gives those that could not, and why. */
    suspend fun copyDetection(from: String, to: Target): Map<String, String> = done(ask(request("copy_detection", from, to.json())))

    suspend fun mode(name: String): Map<String, String> = done(ask(request("mode", name))).also { refresh() }

    private fun done(answer: Answer): Map<String, String> {
        answer.problem?.let { return mapOf("" to it) }
        val all = answer.value as? JSONObject ?: return emptyMap()
        return all.each { id, _ -> id to all.text(id) }.mapNotNull { (id, p) -> p?.let { id to it } }.toMap()
    }

    suspend fun useHub(link: String?): String? {
        started.await()
        val problem = withContext(waiting) { Native.useHub(link).also { hub = Native.hub() } }
        if (problem == null) {
            photos.clear()
            info = Info()
            switches = emptyMap()
            general = emptyMap()
            hubProblem = null
            refresh()
        }
        return problem
    }

    // Photos.

    private fun photoFile(camera: String) = File(app.cacheDir, "photos/" + camera.replace('/', '-') + ".jpg")

    private suspend fun rememberedPhotos() = info.cameras.forEach { c ->
        val photo = withContext(waiting) { runCatching { decode(photoFile(c.id).readBytes(), 640) }.getOrNull() }
        if (photo != null && c.id !in photos) photos[c.id] = photo.asImageBitmap()
    }

    /** New photos of the cameras whose photo is older than this. */
    suspend fun refreshPhotos(olderThan: Long = 20_000) {
        val now = System.currentTimeMillis()
        val old = info.cameras.filter { it.online && now - (photoTimes[it.id] ?: 0) > olderThan }
        old.map { c ->
            photoTimes[c.id] = now
            scope.async {
                val bytes = photo(c.id, main = false) ?: return@async
                val photo = withContext(waiting) {
                    runCatching {
                        photoFile(c.id).apply { parentFile?.mkdirs() }.writeBytes(bytes)
                        decode(bytes, 640)
                    }.getOrNull()
                }
                if (photo != null) photos[c.id] = photo.asImageBitmap()
            }
        }.awaitAll()
    }

    suspend fun photo(camera: String, main: Boolean, second: Boolean = false): ByteArray? =
        bytes(ask(request("photo", camera, if (second) "second" else if (main) "main" else "sub")))

    suspend fun alertPhoto(alert: Long): Bitmap? {
        synchronized(alertPhotos) { alertPhotos[alert] }?.let { return it }
        val bytes = bytes(ask(request("alert_photo", alert))) ?: return null
        val photo = withContext(waiting) { decode(bytes, 1280) } ?: return null
        synchronized(alertPhotos) { alertPhotos[alert] = photo }
        return photo
    }

    private fun bytes(answer: Answer): ByteArray? =
        (answer.value as? String)?.takeIf { answer.kind == "photo" }?.let { Base64.decode(it, Base64.DEFAULT) }

    /** No bigger than needed: the big ones are what fills the memory of an old phone. */
    fun decode(bytes: ByteArray, width: Int): Bitmap? {
        val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, size)
        val options = BitmapFactory.Options().apply {
            inSampleSize = Integer.highestOneBit((size.outWidth / width).coerceAtLeast(1))
        }
        return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
    }

    // News. This runs in its own thread.

    private fun heard(news: Answer) {
        when (news.kind) {
            "alert" -> {
                val alert = Alert.parse(news.value as JSONObject)
                scope.launch { alerts = (listOf(alert) + alerts).distinctBy { it.id }.take(100) }
                Alerts.show(app, alert, null)
            }
            "photo" -> {
                val with = news.value as JSONArray
                val photo = decode(Base64.decode(with.getString(1), Base64.DEFAULT), 1280) ?: return
                val id = with.getLong(0)
                synchronized(alertPhotos) { alertPhotos[id] = photo }
                Alerts.photo(app, id, photo)
            }
            "changed" -> scope.launch { refresh() }
            "hub" -> scope.launch {
                hubProblem = news.value as? String
                if (hubProblem == null) refresh()
            }
        }
    }

    // The settings have the passwords of the cameras: they are encrypted with a key that does not leave the phone.

    private fun key(): ByteArray {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        val wrap = store.getKey("camgrove", null) as? SecretKey
            ?: KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
                val use = KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
                init(
                    KeyGenParameterSpec.Builder("camgrove", use)
                        .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                        .setKeySize(256)
                        .build(),
                )
                generateKey()
            }
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        prefs.getString("key", null)?.let { saved ->
            val bytes = Base64.decode(saved, Base64.NO_WRAP)
            cipher.init(Cipher.DECRYPT_MODE, wrap, GCMParameterSpec(128, bytes, 0, 12))
            return cipher.doFinal(bytes, 12, bytes.size - 12)
        }
        val key = ByteArray(32).also { SecureRandom().nextBytes(it) }
        cipher.init(Cipher.ENCRYPT_MODE, wrap)
        prefs.edit(commit = true) {
            putString("key", Base64.encodeToString(cipher.iv + cipher.doFinal(key), Base64.NO_WRAP))
        }
        return key
    }
}

/** Does something that may fail without harm. */
inline fun quietly(what: () -> Unit) {
    try {
        what()
    } catch (e: Exception) {
        android.util.Log.d("camgrove", "It did not matter", e)
    }
}
