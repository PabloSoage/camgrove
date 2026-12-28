package io.github.pablosoage.camgrove.ui

import androidx.compose.ui.text.input.VisualTransformation
import androidx.activity.compose.LocalActivity
import io.github.pablosoage.camgrove.Lock
import io.github.pablosoage.camgrove.quietly
import android.annotation.SuppressLint
import android.app.NotificationManager
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Bedtime
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.Dns
import androidx.compose.material.icons.rounded.Group
import androidx.compose.material.icons.rounded.Fingerprint
import androidx.compose.material.icons.rounded.Hub
import androidx.compose.material.icons.rounded.Notifications
import androidx.compose.material.icons.rounded.PhoneInTalk
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material.icons.rounded.Shield
import androidx.compose.material.icons.rounded.SystemUpdate
import androidx.compose.material.icons.rounded.Videocam
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import androidx.lifecycle.compose.LifecycleResumeEffect
import io.github.pablosoage.camgrove.Alerts
import io.github.pablosoage.camgrove.AlertService
import io.github.pablosoage.camgrove.Home
import io.github.pablosoage.camgrove.Names
import io.github.pablosoage.camgrove.Native
import io.github.pablosoage.camgrove.R
import io.github.pablosoage.camgrove.Seen
import io.github.pablosoage.camgrove.request
import io.github.pablosoage.camgrove.strings
import io.github.pablosoage.camgrove.update.AppUpdate
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

@Composable
fun SettingsTab() = Column(
    Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp), Arrangement.spacedBy(12.dp),
) {
    val context = LocalContext.current
    val info = Home.info
    Allowances()
    Section(stringResource(R.string.cameras)) {
        info.devices.forEach { d ->
            val cameras = info.cameras.filter { it.device == d.id }
            // One that has never been reached has no cameras yet, and it can be taken away.
            if (d.recorder || cameras.isEmpty()) {
                val count = stringResource(R.string.connected_count, cameras.count { it.online }, cameras.size)
                Line(
                    d.name, icon = Icons.Rounded.Dns, warn = d.problem != null,
                    detail = d.problem?.let { stringResource(Names.problem(it)) } ?: count,
                    onClick = { Navigation.go(Place.Device(d.id)) },
                ) { Text(stringResource(R.string.manage), color = MaterialTheme.colorScheme.primary) }
            }
            cameras.forEach { c ->
                Line(
                    c.name, if (d.recorder) Modifier.padding(start = 20.dp) else Modifier, icon = Icons.Rounded.Videocam,
                    detail = if (!c.online) stringResource(R.string.offline) else d.model.takeIf { !d.recorder },
                    onClick = { Navigation.go(Place.CameraSettings(c.id)) },
                )
            }
        }
        Line(stringResource(if (info.devices.isEmpty()) R.string.add_camera else R.string.add_another), icon = Icons.Rounded.Add, onClick = { Navigation.go(Place.AddCamera) })
    }
    Section(stringResource(R.string.groups)) {
        info.groups.forEach { (g, all) ->
            Line(g, detail = all.joinToString { info.name(it) }, icon = Icons.Rounded.Group, onClick = { Navigation.go(Place.Groups(g)) })
        }
        Line(stringResource(R.string.new_group), icon = Icons.Rounded.Add, onClick = { Navigation.go(Place.Groups(null)) })
    }
    Section(stringResource(R.string.modes)) {
        info.modes.keys.forEach { m -> Line(m, icon = Icons.Rounded.Bedtime, onClick = { Navigation.go(Place.Mode(m)) }) }
        Line(
            stringResource(R.string.new_mode), detail = stringResource(R.string.modes_detail), icon = Icons.Rounded.Add,
            onClick = { Navigation.go(Place.Mode(null)) },
        )
    }
    Section(stringResource(R.string.guards)) {
        info.guards.forEach { g ->
            SwitchLine(g.name, g.on, icon = Icons.Rounded.Shield) { on -> Home.tell(request("set_guard", g.copy(on = on).json())) }
            val hours = g.hours?.let { (from, to) -> " · %02d:%02d – %02d:%02d".format(from / 60, from % 60, to / 60, to % 60) }.orEmpty()
            Line(
                stringResource(R.string.change),
                detail = g.seen.map { stringResource(Names.seen(it)) }.joinToString() + hours + " → " +
                    g.actions.map { stringResource(Names.action(it)) }.joinToString(),
                onClick = { Navigation.go(Place.Guard(g.name)) },
            )
        }
        Line(
            stringResource(R.string.new_guard), detail = stringResource(R.string.guards_detail), icon = Icons.Rounded.Add,
            onClick = { Navigation.go(Place.Guard(null)) },
        )
    }
    Section(stringResource(R.string.alerts)) {
        var on by remember { mutableStateOf(AlertService.on) }
        SwitchLine(stringResource(R.string.alert_me), on, stringResource(R.string.alert_me_detail), Icons.Rounded.Notifications) {
            on = it
            AlertService.on = it
            AlertService.update(context)
        }
        Line(
            stringResource(R.string.how_to_alert), detail = stringResource(R.string.how_to_alert_detail),
            icon = Icons.Rounded.PhoneInTalk, onClick = { Navigation.go(Place.AlertModes) },
        )
    }
    Section(stringResource(R.string.app)) {
        Line(
            stringResource(R.string.hub), detail = Home.hub ?: stringResource(R.string.hub_none), icon = Icons.Rounded.Hub,
            onClick = { Navigation.go(Place.Hub) },
        )
        val activity = LocalActivity.current
        val lockable = remember { Lock.possible(context) }
        SwitchLine(
            stringResource(R.string.lock), Lock.on, stringResource(if (lockable) R.string.lock_detail else R.string.lock_none),
            Icons.Rounded.Fingerprint,
        ) { on -> if (lockable && activity != null) Lock.set(activity, on) }
        val status = AppUpdate.status
        Line(
            stringResource(R.string.version, AppUpdate.installedVersion(context)), icon = Icons.Rounded.SystemUpdate,
            detail = when (status) {
                AppUpdate.Status.UpToDate -> stringResource(R.string.up_to_date)
                AppUpdate.Status.Failed -> stringResource(R.string.update_failed)
                is AppUpdate.Status.Available -> stringResource(R.string.update_available, status.update.version)
                AppUpdate.Status.Checking -> stringResource(R.string.searching)
                AppUpdate.Status.Idle -> stringResource(R.string.check_updates)
            },
            onClick = { AppUpdate.check(context) },
        )
        var onStart by remember { mutableStateOf(AppUpdate.onStart) }
        SwitchLine(stringResource(R.string.check_on_start), onStart) {
            onStart = it
            AppUpdate.onStart = it
        }
    }
}

/** What the phone has to allow for the alerts to come. Nothing is said if it is all right. */
@SuppressLint("BatteryLife")
@Composable
private fun Allowances() {
    val context = LocalContext.current
    var look by remember { mutableIntStateOf(0) }
    LifecycleResumeEffect(Unit) {
        look++
        onPauseOrDispose {}
    }
    val missing = remember(look) { missing(context) }
    if (missing.isEmpty() || !AlertService.on) return
    Section(stringResource(R.string.allow_title)) {
        missing.forEach { (text, intent) ->
            Line(stringResource(text), onClick = { quietly { context.startActivity(intent) } }) {
                Text(stringResource(R.string.allow), color = MaterialTheme.colorScheme.primary)
            }
        }
    }
}

@SuppressLint("BatteryLife", "InlinedApi")
private fun missing(context: Context): List<Pair<Int, Intent>> = buildList {
    val here = "package:${context.packageName}".toUri()
    val manager = context.getSystemService(NotificationManager::class.java)
    if (!manager.areNotificationsEnabled()) {
        val intent = Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName)
        add(R.string.allow_notifications to intent)
    }
    if (!context.getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(context.packageName)) {
        add(R.string.allow_battery to Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, here))
    }
    if (Build.VERSION.SDK_INT >= 34 && !manager.canUseFullScreenIntent()) {
        add(R.string.allow_calls to Intent(Settings.ACTION_MANAGE_APP_USE_FULL_SCREEN_INTENT, here))
    }
}

/** For each thing that can be seen: nothing, a notification, or a call with its photo. */
@Composable
fun AlertModesScreen() = Page(stringResource(R.string.how_to_alert)) {
    Text(stringResource(R.string.alert_modes_detail))
    Seen.ORDER.filter { it != Seen.FACE }.forEach { what ->
        var mode by remember { mutableStateOf(Alerts.mode(what)) }
        Section(stringResource(Names.seen(what))) {
            Row(Modifier.padding(horizontal = 16.dp), Arrangement.spacedBy(8.dp)) {
                listOf(
                    Alerts.NONE to R.string.alert_none, Alerts.NOTIFY to R.string.alert_notify, Alerts.CALL to R.string.alert_call,
                ).forEach { (m, name) ->
                    FilterChip(mode == m, { mode = m; Alerts.setMode(what, m) }, { Text(stringResource(name)) })
                }
            }
        }
    }
    Section(stringResource(R.string.silent_cameras)) {
        Home.info.cameras.forEach { c ->
            var muted by remember { mutableStateOf(Alerts.muted(c.id)) }
            SwitchLine(c.name, !muted) { muted = !it; Alerts.setMuted(c.id, !it) }
        }
    }
}

@Composable
fun AskText(
    title: String,
    start: String = "",
    close: () -> Unit,
    /** The numbers that it can be, if it is one. */
    numbers: IntRange? = null,
    secret: Boolean = false,
    /** Whether there can be nothing. */
    empty: Boolean = false,
    done: (String) -> Unit,
) {
    var text by remember { mutableStateOf(start) }
    val good = if (numbers == null) empty || text.isNotBlank() else text.trim().toIntOrNull()?.let { it in numbers } == true
    val keyboard = if (numbers != null) KeyboardType.Number else if (secret) KeyboardType.Password else KeyboardType.Text
    AlertDialog(
        onDismissRequest = close,
        title = { Text(title) },
        text = {
            OutlinedTextField(
                text, { text = it }, singleLine = true, keyboardOptions = KeyboardOptions(keyboardType = keyboard),
                visualTransformation = if (secret) PasswordVisualTransformation() else VisualTransformation.None,
                supportingText = if (secret) ({ Text(stringResource(R.string.password_kept)) }) else numbers?.let { { Text("${it.first} – ${it.last}") } },
            )
        },
        confirmButton = {
            Button({ close(); done(text.trim()) }, enabled = good) { Text(stringResource(R.string.save)) }
        },
        dismissButton = { TextButton(close) { Text(stringResource(R.string.cancel)) } },
    )
}

@Composable
fun Confirm(text: String, action: String, close: () -> Unit, done: () -> Unit) = AlertDialog(
    onDismissRequest = close,
    text = { Text(text) },
    confirmButton = { Button({ close(); done() }) { Text(action) } },
    dismissButton = { TextButton(close) { Text(stringResource(R.string.cancel)) } },
)

/** The cameras that are found in the network, so that only the password has to be written. */
@Composable
fun AddCameraScreen() = Page(stringResource(R.string.add_camera)) {
    val context = LocalContext.current
    var found by remember { mutableStateOf<List<String>?>(null) }
    var again by remember { mutableIntStateOf(0) }
    var host by rememberSaveable { mutableStateOf("") }
    var user by rememberSaveable { mutableStateOf("admin") }
    var password by remember { mutableStateOf("") }
    var adding by remember { mutableStateOf(false) }
    LaunchedEffect(again) {
        found = null
        val answer = Home.ask(request("discover"))
        found = (answer.value as? JSONArray)?.strings().orEmpty()
    }
    Section(stringResource(R.string.found_here)) {
        val known = Home.info.devices.map { it.host }
        val all = found
        when {
            all == null -> Line(stringResource(R.string.searching)) { CircularProgressIndicator() }
            all.isEmpty() -> Line(stringResource(R.string.none_found))
            else -> all.forEach { a ->
                val there = a in known
                Line(a, detail = if (there) stringResource(R.string.already_added) else null, icon = Icons.Rounded.Videocam, onClick = {
                    if (!there) host = a
                }) { if (host == a) Text("✓") }
            }
        }
        if (all != null) TextButton({ again++ }, Modifier.padding(horizontal = 8.dp)) { Text(stringResource(R.string.search_again)) }
    }
    val wide = Modifier.fillMaxWidth()
    Scanner { found ->
        // The link of a hub goes where all of them do.
        if (found.startsWith("camgrove://")) {
            context.startActivity(Intent(Intent.ACTION_VIEW, found.toUri()).setPackage(context.packageName))
        } else {
            host = found
        }
    }
    OutlinedTextField(host, { host = it.trim() }, wide, label = { Text(stringResource(R.string.address)) }, singleLine = true)
    OutlinedTextField(user, { user = it }, wide, label = { Text(stringResource(R.string.user)) }, singleLine = true)
    OutlinedTextField(
        password, { password = it }, wide, label = { Text(stringResource(R.string.password)) }, singleLine = true,
        visualTransformation = PasswordVisualTransformation(), keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
    )
    Text(stringResource(R.string.password_detail), style = MaterialTheme.typography.bodySmall)
    Button(
        enabled = host.isNotEmpty() && !adding,
        modifier = wide,
        onClick = {
            adding = true
            Home.scope.launch {
                val port = host.substringAfterLast(':', "").toIntOrNull()
                val login = JSONObject().put("host", if (port != null) host.substringBeforeLast(':') else host)
                    .put("port", port ?: 9000).put("user", user).put("password", password)
                val problem = Home.ask(request("add_device", login)).problem
                Home.refresh()
                adding = false
                if (problem != null) {
                    context.say(Names.problem(problem))
                } else {
                    AlertService.update(context)
                    Navigation.back()
                }
            }
        },
    ) { Text(stringResource(if (adding) R.string.connecting else R.string.add)) }
}

@Composable
fun HubScreen() = Page(stringResource(R.string.hub)) {
    val context = LocalContext.current
    Text(stringResource(R.string.hub_detail))
    val hub = Home.hub
    var link by remember { mutableStateOf("") }
    var stopping by remember { mutableStateOf(false) }
    if (hub == null) {
        Scanner { if (it.startsWith("camgrove://")) link = it else context.say(R.string.scan_nothing) }
        OutlinedTextField(link, { link = it.trim() }, Modifier.fillMaxWidth(), label = { Text(stringResource(R.string.hub_link)) })
        Button({ Home.scope.launch { useHub(context, link) } }, Modifier.fillMaxWidth(), enabled = link.startsWith("camgrove://")) {
            Text(stringResource(R.string.use_a_hub))
        }
        return@Page
    }
    Section(hub) {
        Line(stringResource(R.string.hub_leave), icon = Icons.Rounded.Delete, onClick = { stopping = true })
    }
    if (stopping) {
        Confirm(stringResource(R.string.hub_leave_detail), stringResource(R.string.hub_leave), { stopping = false }) {
            Home.scope.launch { Home.useHub(null) }
        }
    }
    var phones by remember { mutableStateOf<List<String>>(emptyList()) }
    var naming by remember { mutableStateOf(false) }
    var shared by remember { mutableStateOf<String?>(null) }
    var look by remember { mutableIntStateOf(0) }
    LaunchedEffect(look) {
        val answer = Home.ask(request("phones"))
        if (answer.kind == "phones") phones = (answer.value as JSONArray).strings()
    }
    Section(stringResource(R.string.phones)) {
        phones.forEach { p ->
            Line(p) {
                IconButton({ Home.scope.launch { Home.ask(request("unpair", p)); look++ } }) {
                    Icon(Icons.Rounded.Delete, stringResource(R.string.remove))
                }
            }
        }
        Line(stringResource(R.string.share), icon = Icons.Rounded.Share, onClick = { naming = true })
    }
    if (naming) {
        AskText(stringResource(R.string.share_name), close = { naming = false }) { name ->
            Home.scope.launch {
                val answer = Home.ask(request("pair", JSONObject().put("name", name).put("address", hub)))
                shared = answer.value as? String
                answer.problem?.let { shared = null; context.say(Names.problem(it)) }
                look++
            }
        }
    }
    shared?.let { Share(it) }
}

@Composable
private fun Share(link: String) {
    val context = LocalContext.current
    val code = remember(link) { Native.qr(link) }
    Text(stringResource(R.string.share_detail))
    if (code != null) {
        val side = kotlin.math.sqrt(code.size.toDouble()).toInt()
        Canvas(Modifier.fillMaxWidth().aspectRatio(1f).background(Color.White).padding(20.dp)) {
            val one = size.width / side
            code.forEachIndexed { i, dark ->
                // A bit bigger, so that no lines are seen between them.
                if (dark == 1.toByte()) drawRect(Color.Black, Offset(i % side * one, i / side * one), Size(one + 0.5f, one + 0.5f))
            }
        }
    }
    FilledTonalButton(
        {
            val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, link)
            context.startActivity(Intent.createChooser(send, null))
        },
        Modifier.fillMaxWidth(),
    ) { Text(stringResource(R.string.send_link)) }
}

suspend fun useHub(context: Context, link: String) {
    val problem = Home.useHub(link)
    AlertService.update(context)
    if (problem != null) context.say(R.string.bad_link) else Navigation.only(Place.Main)
}
