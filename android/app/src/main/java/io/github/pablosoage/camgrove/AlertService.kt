package io.github.pablosoage.camgrove

import android.app.Notification
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.os.Build
import android.os.IBinder
import androidx.core.content.edit

/**
 * Keeps the app awake to hear the cameras or the hub. Nobody else tells it: the notifications of the maker's
 * cloud are only for its own app.
 */
class AlertService : Service() {
    private val network = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) = Native.retry()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(network)
    }

    override fun onDestroy() {
        getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(network)
        super.onDestroy()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == STOP_LISTENING) Listening.stop()
        val type = if (Build.VERSION.SDK_INT >= 34) ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE else 0
        quietly {
            if (type != 0) startForeground(1, notification(), type) else startForeground(1, notification())
        }
        if (!wanted()) stopSelf()
        return START_STICKY
    }

    private fun notification(): Notification {
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
        )
        val listening = Listening.camera
        val builder = Notification.Builder(this, Alerts.WATCHING)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(
                if (listening == null) getString(R.string.watching)
                else getString(R.string.listening_to, Home.info.name(listening)),
            )
            .setContentIntent(open)
            .setOngoing(true)
        if (listening != null) {
            val stop = PendingIntent.getService(
                this, 2, Intent(this, AlertService::class.java).setAction(STOP_LISTENING), PendingIntent.FLAG_IMMUTABLE,
            )
            builder.addAction(Notification.Action.Builder(null, getString(R.string.stop), stop).build())
        }
        return builder.build()
    }

    companion object {
        private const val STOP_LISTENING = "stop_listening"

        var on: Boolean
            get() = Home.prefs.getBoolean("alerts", true)
            set(value) = Home.prefs.edit { putBoolean("alerts", value) }

        private fun wanted() = Listening.camera != null || (on && (Home.info.cameras.isNotEmpty() || Home.hub != null))

        /** Starts it, stops it or changes what it says, as it has to be. */
        fun update(context: Context) {
            val intent = Intent(context, AlertService::class.java)
            // From the background it may not be allowed; it is tried again when the app opens.
            if (wanted()) quietly { context.startForegroundService(intent) } else context.stopService(intent)
        }
    }
}

/** After the phone starts, or the app is updated, somebody has to go on watching. */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action in listOf(Intent.ACTION_BOOT_COMPLETED, Intent.ACTION_MY_PACKAGE_REPLACED)) {
            AlertService.update(context)
        }
    }
}
