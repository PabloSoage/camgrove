package io.github.pablosoage.camgrove

import android.Manifest
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Notifications
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material.icons.rounded.Videocam
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import io.github.pablosoage.camgrove.ui.AddCameraScreen
import io.github.pablosoage.camgrove.ui.AlertModesScreen
import io.github.pablosoage.camgrove.ui.AlertsTab
import io.github.pablosoage.camgrove.ui.CameraSettingsScreen
import io.github.pablosoage.camgrove.ui.DetectionScreen
import io.github.pablosoage.camgrove.ui.DeviceScreen
import io.github.pablosoage.camgrove.ui.DocumentScreen
import io.github.pablosoage.camgrove.ui.DocumentsScreen
import io.github.pablosoage.camgrove.ui.Confirm
import io.github.pablosoage.camgrove.ui.GroupScreen
import io.github.pablosoage.camgrove.ui.GuardScreen
import io.github.pablosoage.camgrove.ui.HomeTab
import io.github.pablosoage.camgrove.ui.HubScreen
import io.github.pablosoage.camgrove.ui.LiveScreen
import io.github.pablosoage.camgrove.ui.LockScreen
import io.github.pablosoage.camgrove.ui.ModeScreen
import io.github.pablosoage.camgrove.ui.Navigation
import io.github.pablosoage.camgrove.ui.Place
import io.github.pablosoage.camgrove.ui.UsersScreen
import io.github.pablosoage.camgrove.ui.RecordedScreen
import io.github.pablosoage.camgrove.ui.RecordingsScreen
import io.github.pablosoage.camgrove.ui.SettingsTab
import io.github.pablosoage.camgrove.ui.Theme
import io.github.pablosoage.camgrove.ui.WallScreen
import io.github.pablosoage.camgrove.ui.useHub
import io.github.pablosoage.camgrove.update.AppUpdate
import io.github.pablosoage.camgrove.update.UpdateDialog
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {
    private val permission = registerForActivityResult(ActivityResultContracts.RequestPermission()) {}
    private var link by mutableStateOf<String?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        if (savedInstanceState == null) take(intent)
        if (Build.VERSION.SDK_INT >= 33 && AlertService.on) permission.launch(Manifest.permission.POST_NOTIFICATIONS)
        AppUpdate.checkOnStart(this)
        setContent {
            Theme {
                if (Lock.closed) {
                    LockScreen()
                    return@Theme
                }
                Screens()
                // Whatever is on the screen: nobody goes to the settings to see if there is a new one.
                val update = AppUpdate.status
                if (update is AppUpdate.Status.Available && !AppUpdate.dismissed) {
                    UpdateDialog(update.update) { AppUpdate.dismissed = true }
                }
                // A link may come from anybody: it is asked before the cameras are changed for those of others.
                link?.let { l ->
                    Confirm(
                        stringResource(R.string.hub_ask, l.removePrefix("camgrove://").substringBefore('/')),
                        stringResource(R.string.use_a_hub), { link = null },
                    ) { Home.scope.launch { useHub(this@MainActivity, l) } }
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        take(intent)
    }

    override fun onStart() {
        super.onStart()
        Lock.seen(this)
        AlertService.update(this)
    }

    override fun onStop() {
        super.onStop()
        if (!isChangingConfigurations) Lock.left()
    }

    private fun take(intent: Intent) {
        intent.data?.takeIf { it.scheme == "camgrove" }?.let { link = it.toString() }
        intent.getStringExtra(CAMERA)?.let {
            Alerts.dismiss(this, it)
            Navigation.only(Place.Live(it))
        }
    }

    companion object {
        private const val CAMERA = "camera"

        fun live(context: Context, camera: String): Intent = Intent(context, MainActivity::class.java)
            .putExtra(CAMERA, camera).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
    }
}

@Composable
private fun Screens() {
    BackHandler(Navigation.stack.size > 1) { Navigation.back() }
    val here = Navigation.here
    val kept = rememberSaveableStateHolder()
    // What a screen remembers does not go to the next one.
    key(here) {
        when (here) {
            // Except in the first one: whoever comes back finds it as it was.
            Place.Main -> kept.SaveableStateProvider("main") { Tabs() }
            is Place.Live -> LiveScreen(here.camera)
            is Place.Wall -> WallScreen(here.target)
            is Place.Recorded -> RecordedScreen(here.camera, here.start, here.end)
            is Place.Recordings -> RecordingsScreen(here.camera)
            is Place.CameraSettings -> CameraSettingsScreen(here.camera)
            is Place.Detection -> DetectionScreen(here.camera)
            is Place.Device -> DeviceScreen(here.id)
            is Place.Users -> UsersScreen(here.device)
            is Place.Documents -> DocumentsScreen(here.camera)
            is Place.Document -> DocumentScreen(here.camera, here.name, here.canWrite)
            Place.AddCamera -> AddCameraScreen()
            is Place.Groups -> GroupScreen(here.name)
            is Place.Mode -> ModeScreen(here.name)
            is Place.Guard -> GuardScreen(here.name)
            Place.AlertModes -> AlertModesScreen()
            Place.Hub -> HubScreen()
        }
    }
}

@Composable
private fun Tabs() {
    var tab by rememberSaveable { mutableIntStateOf(0) }
    BackHandler(tab != 0) { tab = 0 }
    val context = LocalContext.current
    val cameras = Home.info.cameras.size
    val kept = rememberSaveableStateHolder()
    LaunchedEffect(cameras) { AlertService.update(context) }
    Scaffold(
        bottomBar = {
            NavigationBar {
                listOf(
                    Icons.Rounded.Videocam to R.string.cameras,
                    Icons.Rounded.Notifications to R.string.alerts,
                    Icons.Rounded.Settings to R.string.settings,
                ).forEachIndexed { i, (icon, name) ->
                    NavigationBarItem(tab == i, { tab = i }, { Icon(icon, null) }, label = { Text(stringResource(name)) })
                }
            }
        },
    ) { padding ->
        Box(Modifier.padding(padding)) {
            kept.SaveableStateProvider(tab) {
                when (tab) {
                    0 -> HomeTab()
                    1 -> AlertsTab()
                    else -> SettingsTab()
                }
            }
        }
    }
}
