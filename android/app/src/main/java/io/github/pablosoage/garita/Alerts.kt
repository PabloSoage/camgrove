package io.github.pablosoage.garita

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Person
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.drawable.Icon
import android.media.AudioAttributes
import android.media.Ringtone
import android.media.RingtoneManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.VibrationEffect
import android.os.Vibrator
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import androidx.core.graphics.scale
import kotlinx.coroutines.launch

/** How the phone says that a camera saw something. */
object Alerts {
    const val NONE = "none"
    const val NOTIFY = "notify"
    const val CALL = "call"
    const val WATCHING = "watching"
    private const val RING_MS = 40_000L

    /** What is ringing now, for its screen. */
    var ringing by mutableStateOf<Alert?>(null)
        private set
    var ringingPhoto by mutableStateOf<Bitmap?>(null)
        private set
    private val shown = LinkedHashMap<Long, Pair<Alert, String>>()
    private val main = Handler(Looper.getMainLooper())
    private var ringtone: Ringtone? = null

    fun channels(context: Context) {
        fun channel(id: String, name: Int, importance: Int, set: NotificationChannel.() -> Unit = {}) =
            NotificationChannel(id, context.getString(name), importance).apply(set)
        context.getSystemService(NotificationManager::class.java).createNotificationChannels(
            listOf(
                channel(NOTIFY, R.string.channel_alerts, NotificationManager.IMPORTANCE_HIGH),
                // The sound is played apart: a channel cannot repeat it on every phone.
                channel(CALL, R.string.channel_calls, NotificationManager.IMPORTANCE_HIGH) {
                    setSound(null, null)
                    lockscreenVisibility = Notification.VISIBILITY_PUBLIC
                },
                channel(WATCHING, R.string.channel_watching, NotificationManager.IMPORTANCE_LOW) { setShowBadge(false) },
            ),
        )
    }

    /** What to do when this is seen. */
    fun mode(what: String): String =
        Home.prefs.getString("alert_$what", null) ?: if (what == Seen.VISITOR) CALL else NOTIFY

    fun setMode(what: String, mode: String) = Home.prefs.edit { putString("alert_$what", mode) }

    fun muted(camera: String): Boolean = camera in Home.prefs.getStringSet("muted", emptySet()).orEmpty()

    fun setMuted(camera: String, on: Boolean) = Home.prefs.edit {
        val all = Home.prefs.getStringSet("muted", emptySet()).orEmpty()
        putStringSet("muted", if (on) all + camera else all - camera)
    }

    /** Until when nothing sounds, in milliseconds since 1970. */
    var quietUntil: Long
        get() = Home.prefs.getLong("quiet", 0)
        set(value) = Home.prefs.edit { putLong("quiet", value) }

    private fun allowed(context: Context) = Build.VERSION.SDK_INT < 33 ||
        context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED

    fun show(context: Context, alert: Alert, photo: Bitmap?) {
        val mode = when {
            muted(alert.camera) || System.currentTimeMillis() < quietUntil -> NONE
            else -> mode(alert.what)
        }
        if (mode == NONE || !allowed(context)) return
        synchronized(shown) {
            shown[alert.id] = alert to mode
            while (shown.size > 20) shown.remove(shown.keys.first())
        }
        if (mode == CALL) ring(context, alert)
        post(context, alert, mode, photo)
    }

    /** The photo came: the same notification, now with it. */
    fun photo(context: Context, id: Long, photo: Bitmap) {
        main.post { if (ringing?.id == id) ringingPhoto = photo }
        val (alert, mode) = synchronized(shown) { shown[id] } ?: return
        // If it was already taken away, it does not come back.
        val manager = context.getSystemService(NotificationManager::class.java)
        if (manager.activeNotifications.any { it.id == number(alert) }) post(context, alert, mode, photo)
    }

    private fun number(alert: Alert) = 1000 + (alert.camera.hashCode() and 0xffff)

    private fun post(context: Context, alert: Alert, mode: String, photo: Bitmap?) {
        val number = number(alert)
        val view = PendingIntent.getActivity(
            context, number, MainActivity.live(context, alert.camera),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val title = alert.name
        val text = context.getString(Names.seen(alert.what))
        val builder = Notification.Builder(context, mode)
            .setSmallIcon(R.drawable.ic_notification)
            .setColor(0xff155e63.toInt())
            .setContentTitle(title)
            .setContentText(text)
            .setWhen(alert.at)
            .setShowWhen(true)
            .setAutoCancel(true)
            .setOnlyAlertOnce(photo != null)
            .setContentIntent(view)
        if (mode == CALL) {
            val dismiss = AlertReceiver.intent(context, AlertReceiver.DISMISS, alert)
            val screen = PendingIntent.getActivity(
                context, number + 1, Intent(context, CallActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            builder.setCategory(Notification.CATEGORY_CALL).setFullScreenIntent(screen, true).setOngoing(true)
                .setTimeoutAfter(RING_MS).setDeleteIntent(dismiss)
            if (Build.VERSION.SDK_INT >= 31) {
                val who = Person.Builder().setName("$title · $text").setImportant(true)
                photo?.let { who.setIcon(Icon.createWithBitmap(square(it))) }
                builder.setStyle(Notification.CallStyle.forIncomingCall(who.build(), dismiss, view))
            } else {
                builder.addAction(action(context, R.string.dismiss, dismiss))
                    .addAction(action(context, R.string.view, view))
                photo?.let { builder.setLargeIcon(square(it)) }
            }
        } else {
            builder.setCategory(Notification.CATEGORY_ALARM)
                .addAction(action(context, R.string.sound_siren, AlertReceiver.intent(context, AlertReceiver.SIREN, alert)))
            photo?.let {
                builder.setLargeIcon(square(it))
                    .setStyle(Notification.BigPictureStyle().bigPicture(it).bigLargeIcon(null as Bitmap?))
            }
        }
        val manager = context.getSystemService(NotificationManager::class.java)
        // A phone may refuse the style of a call; the alert comes all the same.
        runCatching { manager.notify(number, builder.build()) }.onFailure {
            builder.setStyle(null)
            quietly { manager.notify(number, builder.build()) }
        }
    }

    private fun action(context: Context, name: Int, intent: PendingIntent) =
        Notification.Action.Builder(null, context.getString(name), intent).build()

    private fun square(photo: Bitmap): Bitmap {
        val side = minOf(photo.width, photo.height)
        val cut = Bitmap.createBitmap(photo, (photo.width - side) / 2, (photo.height - side) / 2, side, side)
        return cut.scale(256, 256)
    }

    private fun ring(context: Context, alert: Alert) = main.post {
        ringing = alert
        ringingPhoto = null
        if (ringtone == null) {
            val use = AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_NOTIFICATION_RINGTONE)
                .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION).build()
            val uri = RingtoneManager.getActualDefaultRingtoneUri(context, RingtoneManager.TYPE_RINGTONE)
            ringtone = runCatching { RingtoneManager.getRingtone(context, uri) }.getOrNull()?.apply {
                audioAttributes = use
                isLooping = true
                quietly { play() }
            }
            val wave = VibrationEffect.createWaveform(longArrayOf(0, 700, 500), 0)
            @Suppress("DEPRECATION")
            context.getSystemService(Vibrator::class.java)?.vibrate(wave, use)
        }
        main.removeCallbacks(timeout)
        main.postDelayed(timeout, RING_MS)
        stopRinging = { context.getSystemService(Vibrator::class.java)?.cancel() }
    }

    private var stopRinging = {}
    private val timeout = Runnable { silence() }

    /** Nobody has to be called any more. */
    fun silence() {
        main.removeCallbacks(timeout)
        ringtone?.stop()
        ringtone = null
        stopRinging()
        ringing = null
    }

    fun dismiss(context: Context, camera: String) {
        main.post { silence() }
        context.getSystemService(NotificationManager::class.java).cancel(1000 + (camera.hashCode() and 0xffff))
    }
}

/** What is tapped in a notification without opening the app. */
class AlertReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val camera = intent.getStringExtra("camera") ?: return
        Alerts.dismiss(context, camera)
        if (intent.action != SIREN) return
        val working = goAsync()
        Home.scope.launch {
            try {
                Home.act(Actions.SIREN, true, Target.These(listOf(camera)))
            } finally {
                working.finish()
            }
        }
    }

    companion object {
        const val DISMISS = "dismiss"
        const val SIREN = "siren"

        fun intent(context: Context, what: String, alert: Alert): PendingIntent = PendingIntent.getBroadcast(
            context, alert.camera.hashCode(),
            Intent(context, AlertReceiver::class.java).setAction(what).putExtra("camera", alert.camera),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }
}
