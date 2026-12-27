package io.github.pablosoage.camgrove

import android.app.Application

class App : Application() {
    override fun onCreate() {
        super.onCreate()
        Alerts.channels(this)
        Home.start(this)
    }
}
