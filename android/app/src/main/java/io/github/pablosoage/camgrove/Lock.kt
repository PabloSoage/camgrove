package io.github.pablosoage.camgrove

import android.app.Activity
import android.app.KeyguardManager
import android.content.Context
import android.hardware.biometrics.BiometricManager.Authenticators.BIOMETRIC_WEAK
import android.hardware.biometrics.BiometricManager.Authenticators.DEVICE_CREDENTIAL
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import android.os.SystemClock
import android.view.WindowManager
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit

/**
 * Asks for the fingerprint or the face to open the app, or for the pattern or the code of the phone if there are none.
 * It is off unless somebody turns it on. The alerts and the calls of the cameras go on coming as always.
 */
object Lock {
    /** Going out for less than this, as to look at a message, does not close it. */
    private const val GRACE = 60_000L

    var on by mutableStateOf(Home.prefs.getBoolean("lock", false))
        private set
    var closed by mutableStateOf(on)
        private set
    private var left = 0L
    private var asking = false

    /** It asks by itself only once: after saying no, there is a button. */
    private var fresh = true

    /** Whether the phone has something to ask for. */
    fun possible(context: Context) = context.getSystemService(KeyguardManager::class.java).isDeviceSecure

    /** Turns it on or off, if it is the owner who does it. */
    fun set(activity: Activity, on: Boolean) = ask(activity) {
        Home.prefs.edit { putBoolean("lock", on) }
        this.on = on
        hide(activity)
    }

    fun openAlone(activity: Activity) {
        if (fresh) open(activity)
    }

    fun open(activity: Activity) {
        fresh = false
        // To take the lock off the phone its code was needed: this must not leave the owner out.
        if (possible(activity)) ask(activity) { closed = false } else closed = false
    }

    fun seen(activity: Activity) {
        if (on && left != 0L && SystemClock.elapsedRealtime() - left > GRACE) closed = true
        left = 0L
        hide(activity)
    }

    fun left() {
        left = SystemClock.elapsedRealtime()
        // The page that asks for the code also hides this one.
        if (!asking) fresh = true
    }

    /** With the lock, the cameras are not seen in the list of open apps either. */
    private fun hide(activity: Activity) {
        if (Build.VERSION.SDK_INT >= 33) {
            activity.setRecentsScreenshotEnabled(!on)
        } else {
            val secure = WindowManager.LayoutParams.FLAG_SECURE
            activity.window.setFlags(if (on) secure else 0, secure)
        }
    }

    private fun ask(activity: Activity, then: () -> Unit) {
        if (asking) return
        asking = true
        val prompt = BiometricPrompt.Builder(activity).setTitle(activity.getString(R.string.lock_ask))
        if (Build.VERSION.SDK_INT >= 30) {
            prompt.setAllowedAuthenticators(BIOMETRIC_WEAK or DEVICE_CREDENTIAL)
        } else {
            @Suppress("DEPRECATION")
            prompt.setDeviceCredentialAllowed(true)
        }
        val answer = object : BiometricPrompt.AuthenticationCallback() {
            override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                asking = false
                then()
            }

            override fun onAuthenticationError(code: Int, message: CharSequence) {
                asking = false
            }
        }
        prompt.build().authenticate(CancellationSignal(), activity.mainExecutor, answer)
    }
}
