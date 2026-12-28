package io.github.pablosoage.camgrove

import android.view.Surface

/** What is in Rust (crates/android). What says that it waits must not be called from the thread of the screen. */
object Native {
    init {
        System.loadLibrary("camgrove")
    }

    /** Null, or what went wrong. */
    @JvmStatic external fun start(folder: String, key: ByteArray): String?

    /** Asks for something in JSON, and waits. */
    @JvmStatic external fun ask(request: String): String

    /** Waits up to half a minute for something to happen. */
    @JvmStatic external fun news(): String?

    /** Null for none. Gives what went wrong. Waits. */
    @JvmStatic external fun useHub(link: String?): String?
    @JvmStatic external fun hub(): String?

    /** The network changed. */
    @JvmStatic external fun retry()

    /** The dark squares of a QR, in rows of the side of the square, as 1. */
    @JvmStatic external fun qr(text: String): ByteArray?

    /** The number of a device or the link of a hub, in the QR of a picture: how light each point is, in rows of [row] bytes. */
    @JvmStatic external fun findQr(light: ByteArray, width: Int, height: Int, row: Int): String?

    /** What there is now, or a recording if [times] is `from/to`. [second]: of the other lens. Without [surface], only the sound. */
    @JvmStatic external fun open(
        camera: String, times: String?, main: Boolean, second: Boolean, surface: Surface?, sound: Boolean,
    ): Long
    @JvmStatic external fun state(view: Long): String?
    @JvmStatic external fun sound(view: Long, on: Boolean)
    @JvmStatic external fun pause(view: Long, on: Boolean)
    @JvmStatic external fun speed(view: Long, percent: Int)

    /** Saves what is seen in a detached descriptor, or stops with -1. */
    @JvmStatic external fun save(view: Long, fd: Int): Boolean
    @JvmStatic external fun close(view: Long)

    /** Saves a recording in a detached descriptor, and waits until its end. */
    @JvmStatic external fun clip(camera: String, times: String, main: Boolean, fd: Int): String?

    /** Waits. */
    @JvmStatic external fun talk(camera: String): Long
    @JvmStatic external fun talkRate(talk: Long): Int
    @JvmStatic external fun say(talk: Long, samples: ShortArray, count: Int): Boolean
    @JvmStatic external fun hangUp(talk: Long)
}
