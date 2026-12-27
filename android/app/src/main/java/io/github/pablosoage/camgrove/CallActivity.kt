package io.github.pablosoage.camgrove

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Campaign
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Videocam
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.pablosoage.camgrove.ui.Alarm
import io.github.pablosoage.camgrove.ui.Theme
import io.github.pablosoage.camgrove.ui.sayProblems
import kotlinx.coroutines.launch

/** A camera calls: its photo fills the screen, also over the lock, and there are three big buttons. */
class CallActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val dark = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
        enableEdgeToEdge(dark, dark)
        setContent { Theme { Call() } }
    }

    @Composable
    private fun Call() {
        val ringing = Alerts.ringing
        LaunchedEffect(ringing) { if (ringing == null) finish() }
        // While it closes, the last one goes on being seen.
        val last = remember { arrayOf<Alert?>(null) }
        if (ringing != null) last[0] = ringing
        val alert = last[0] ?: return
        Box(Modifier.fillMaxSize().background(Color(0xff0a2a33))) {
            Alerts.ringingPhoto?.let {
                Image(it.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Fit)
            }
            Column(
                Modifier.fillMaxWidth().background(Color(0x99000000)).statusBarsPadding().padding(24.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Text(alert.name, style = MaterialTheme.typography.headlineLarge, color = Color.White)
                Text(stringResource(Names.seen(alert.what)), style = MaterialTheme.typography.titleLarge, color = Color.White)
            }
            Row(
                Modifier.align(Alignment.BottomCenter).fillMaxWidth().navigationBarsPadding().padding(bottom = 40.dp),
                Arrangement.SpaceEvenly,
            ) {
                Round(Icons.Rounded.Close, R.string.dismiss, Color(0xff5f6368)) { Alerts.dismiss(this@CallActivity, alert.camera) }
                Round(Icons.Rounded.Campaign, R.string.siren, Alarm) {
                    Alerts.dismiss(this@CallActivity, alert.camera)
                    val app = applicationContext
                    Home.scope.launch { app.sayProblems(Home.act(Actions.SIREN, true, Target.These(listOf(alert.camera)))) }
                }
                Round(Icons.Rounded.Videocam, R.string.view, Color(0xff1e8e3e)) {
                    // If it is locked, the phone asks for its code first.
                    startActivity(MainActivity.live(this@CallActivity, alert.camera))
                    Alerts.dismiss(this@CallActivity, alert.camera)
                }
            }
        }
    }

    @Composable
    private fun Round(icon: ImageVector, text: Int, color: Color, onClick: () -> Unit) =
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Surface(onClick, shape = CircleShape, color = color) {
                Box(Modifier.size(84.dp), Alignment.Center) { Icon(icon, null, Modifier.size(42.dp), tint = Color.White) }
            }
            Text(stringResource(text), Modifier.padding(top = 8.dp), color = Color.White, style = MaterialTheme.typography.titleMedium)
        }
}
