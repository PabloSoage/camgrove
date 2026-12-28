package io.github.pablosoage.camgrove.ui

import io.github.pablosoage.camgrove.Setting
import androidx.compose.runtime.saveable.rememberSaveable
import android.content.Context
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CenterFocusStrong
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.Email
import androidx.compose.material.icons.rounded.Storage
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.pablosoage.camgrove.Camera
import io.github.pablosoage.camgrove.Device
import io.github.pablosoage.camgrove.Home
import io.github.pablosoage.camgrove.Names
import io.github.pablosoage.camgrove.R
import io.github.pablosoage.camgrove.objects
import io.github.pablosoage.camgrove.request
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

/** An NVR: its cameras, its switches, its disks and who enters it. */
@Composable
fun DeviceScreen(id: String) = Page(Home.info.device(id)?.name.orEmpty()) {
    val device = Home.info.device(id) ?: return@Page
    val cameras = Home.info.cameras.filter { it.device == id }
    device.problem?.let { Problem(stringResource(Names.problem(it))) }
    var page by rememberSaveable { mutableStateOf("general") }
    Pages(listOf("general", "notices", "clock", "network", "more"), page) { page = it }
    if (page == "general") Cameras(device, cameras)
    Machine(device, page)
    // Its documents are asked for through a camera that is connected.
    if (page == "more") {
        val through = (cameras.firstOrNull { it.online } ?: cameras.firstOrNull())?.id ?: "$id/0"
        Section { Line(stringResource(R.string.advanced), onClick = { Navigation.go(Place.Documents(through)) }) }
    }
}

@Composable
private fun Cameras(device: Device, cameras: List<Camera>) {
    val context = LocalContext.current
    val id = device.id
    var removing by remember { mutableStateOf<Camera?>(null) }
    Section(stringResource(R.string.cameras)) {
        cameras.forEach { c ->
            Line(
                c.name, detail = stringResource(if (c.online) R.string.connected else R.string.offline),
                onClick = { Navigation.go(Place.CameraSettings(c.id)) },
            ) {
                IconButton({ Navigation.go(Place.Detection(c.id)) }) {
                    Icon(Icons.Rounded.CenterFocusStrong, "${stringResource(R.string.section_detection)}: ${c.name}")
                }
                IconButton({ removing = c }) {
                    Icon(Icons.Rounded.Delete, "${stringResource(R.string.remove_camera)}: ${c.name}")
                }
            }
        }
        if (device.recorder) Text(stringResource(R.string.free_channel), Modifier.padding(16.dp, 8.dp), style = MaterialTheme.typography.bodySmall)
    }
    removing?.let { c ->
        val text = stringResource(R.string.remove_camera)
        Confirm("$text: ${c.name}?\n\n${stringResource(R.string.hide_camera_detail)}", text, { removing = null }) {
            Home.tell(request("hide", c.id, true))
        }
    }
    if (device.hidden.isNotEmpty()) {
        Section(stringResource(R.string.removed_cameras)) {
            device.hidden.forEach { (channel, name) ->
                Line(name.ifEmpty { "${channel + 1}" }) {
                    TextButton({ Home.tell(request("hide", "$id/$channel", false)) }) { Text(stringResource(R.string.show_camera)) }
                }
            }
        }
    }
    Home.general[id]?.let { all ->
        Section(stringResource(R.string.general)) {
            Text(stringResource(R.string.general_detail), Modifier.padding(horizontal = 16.dp), style = MaterialTheme.typography.bodySmall)
            all.forEach { (action, on) ->
                SwitchLine(stringResource(Names.action(action)), on) { wanted ->
                    Home.scope.launch {
                        Home.ask(request("set_general", id, action, wanted)).problem?.let { context.say(Names.problem(it)) }
                        Home.refresh()
                    }
                }
            }
        }
    }
}

/** The settings of a whole device, and as it has them. */
private class OfDevice(private val id: String) {
    var all by mutableStateOf<List<Setting>?>(null)
    var sent by mutableStateOf<List<Setting>>(emptyList())

    suspend fun look(context: Context) {
        val answer = Home.ask(request("device_settings", id))
        answer.problem?.let { context.say(Names.problem(it)) }
        sent = (answer.value as? JSONArray)?.takeIf { answer.kind == "settings" }?.objects()?.map(Setting::parse).orEmpty()
        all = sent
    }

    fun edit(s: Setting, value: String) {
        all = all?.map { if (it.id == s.id) it.copy(value = value) else it }
    }

    fun changed(section: String) = all.orEmpty().filter { s -> s.section == section && sent.any { it.id == s.id && it.value != s.value } }

    fun save(context: Context, changes: List<Setting>) = Home.scope.launch {
        val problem = Home.ask(request("set_device", id, JSONArray(changes.map { JSONArray(listOf(it.id, it.value)) }))).problem
        context.say(problem?.let { Names.problem(it) } ?: R.string.done)
        look(context)
    }
}

@Composable
private fun DeviceSettings(of: OfDevice, page: String) {
    val context = LocalContext.current
    val all = of.all ?: return LinearProgressIndicator(Modifier.fillMaxWidth())
    var asked by remember { mutableStateOf<List<Setting>?>(null) }
    all.filter { it.page == page }.groupBy { it.section }.forEach { (section, ours) ->
        Section(stringResource(Names.section(section))) {
            About(section)
            ours.forEach { s ->
                SettingLine(s) {
                    of.edit(s, it)
                    if (!s.together && it != s.value) of.save(context, listOf(s.copy(value = it)))
                }
            }
            if (ours[0].together) {
                val new = of.changed(section)
                // This one is asked twice: with a mistake, somebody has to go to where the device is.
                Button(
                    { if (section == "network") asked = new else of.save(context, new) },
                    Modifier.fillMaxWidth().padding(16.dp, 8.dp), enabled = new.isNotEmpty(),
                ) { Text(stringResource(R.string.save)) }
                if (new.isNotEmpty()) Text(stringResource(R.string.unsaved), Modifier.padding(horizontal = 16.dp), style = MaterialTheme.typography.bodySmall)
            }
        }
    }
    asked?.let { new ->
        Confirm(stringResource(R.string.about_network), stringResource(R.string.change_network), { asked = null }) { of.save(context, new) }
    }
}

/** What is of the whole of a device, also when it is only a camera. */
@Composable
fun Machine(device: Device, page: String) {
    val context = LocalContext.current
    val settings = remember(device.id) { OfDevice(device.id) }
    LaunchedEffect(settings) { settings.look(context) }
    var look by remember { mutableIntStateOf(0) }
    var disks by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var formatting by remember { mutableStateOf<Int?>(null) }
    var naming by remember { mutableStateOf(false) }
    var asked by remember { mutableStateOf<Pair<Int, () -> Unit>?>(null) }
    LaunchedEffect(look) {
        val answer = Home.ask(request("disks", device.id))
        disks = (answer.value as? JSONArray)?.takeIf { answer.kind == "disks" }?.objects().orEmpty()
    }
    fun order(request: String, good: Int = R.string.done, then: suspend () -> Unit = {}) = Home.scope.launch {
        context.say(Home.ask(request).problem?.let { Names.problem(it) } ?: good)
        then()
    }
    if (page in listOf("notices", "clock", "network")) DeviceSettings(settings, page)
    if (page == "general" && disks.isNotEmpty()) {
        Section(stringResource(R.string.disks)) {
            disks.forEach { d ->
                val (number, size, free) = Triple(d.getInt("number"), d.getLong("size"), d.getLong("free"))
                val ready = d.getBoolean("ready")
                Line(
                    stringResource(R.string.disk_number, "${number + 1}"), icon = Icons.Rounded.Storage, warn = !ready,
                    detail = if (ready) stringResource(R.string.disk_free, "${free / 1000}", "${size / 1000}") else stringResource(R.string.disk_bad),
                ) { TextButton({ formatting = number }) { Text(stringResource(R.string.format_disk)) } }
                if (ready && size > 0) {
                    LinearProgressIndicator({ 1 - free.toFloat() / size }, Modifier.fillMaxWidth().padding(16.dp, 4.dp))
                }
            }
        }
    }
    formatting?.let { n ->
        FormatDialog({ formatting = null }) { order(request("format", device.id, n), R.string.format_done) { look++ } }
    }
    if (page == "notices") Section {
        Line(
            stringResource(R.string.email_test), detail = stringResource(R.string.email_test_detail), icon = Icons.Rounded.Email,
            onClick = { order(request("try_email", device.id), R.string.email_sent) },
        )
    }
    if (page == "network") Section {
        // Its only address may be its number: there is nothing to go back to.
        val only = device.host.matches(Regex("[A-Z0-9]{16}"))
        SwitchLine(stringResource(R.string.anywhere), device.anywhere, stringResource(R.string.anywhere_detail), enabled = !only) { on ->
            order(request("anywhere", device.id, on)) { Home.refresh() }
        }
        Line(stringResource(R.string.users), onClick = { Navigation.go(Place.Users(device.id)) })
    }
    if (page == "general") Section("${device.model} · ${device.firmware}") {
        Line(stringResource(R.string.name), onClick = { naming = true }, icon = Icons.Rounded.Edit) { Text(device.name) }
        Line(stringResource(R.string.set_clock), onClick = { order(request("maintain", device.id, "set_clock")) })
        listOf(R.string.reboot to "reboot", R.string.update_camera to "update").forEach { (text, what) ->
            Line(stringResource(text), onClick = { asked = text to { order(request("maintain", device.id, what)) } })
        }
        Line(stringResource(R.string.remove_camera), icon = Icons.Rounded.Delete, onClick = {
            asked = R.string.remove_camera to {
                Home.tell(request("remove_device", device.id))
                Navigation.only(Place.Main)
            }
        })
    }
    if (naming) {
        AskText(stringResource(R.string.name), device.name, { naming = false }) {
            order(request("rename", device.id, it)) { Home.refresh() }
        }
    }
    asked?.let { (text, what) ->
        Confirm("${stringResource(text)}: ${device.name}?", stringResource(text), { asked = null }, what)
    }
}

/** Nobody loses what is recorded with one touch. */
@Composable
private fun FormatDialog(close: () -> Unit, format: () -> Unit) {
    var sure by remember { mutableStateOf(false) }
    AlertDialog(
        onDismissRequest = close,
        title = { Text(stringResource(R.string.format_disk)) },
        text = {
            Column {
                Text(stringResource(R.string.format_detail))
                Line(stringResource(R.string.format_sure), onClick = { sure = !sure }) { Checkbox(sure, { sure = it }) }
            }
        },
        confirmButton = {
            Button({ close(); format() }, enabled = sure, colors = ButtonDefaults.buttonColors(Alarm, Color.White)) {
                Text(stringResource(R.string.format_disk))
            }
        },
        dismissButton = { TextButton(close) { Text(stringResource(R.string.cancel)) } },
    )
}
