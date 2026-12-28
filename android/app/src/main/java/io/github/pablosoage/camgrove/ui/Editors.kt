package io.github.pablosoage.camgrove.ui

import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.foundation.layout.widthIn
import android.app.TimePickerDialog
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CenterFocusStrong
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.Dns
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.pablosoage.camgrove.Actions
import io.github.pablosoage.camgrove.Encoding
import io.github.pablosoage.camgrove.Guard
import io.github.pablosoage.camgrove.Home
import io.github.pablosoage.camgrove.Names
import io.github.pablosoage.camgrove.R
import io.github.pablosoage.camgrove.Seen
import io.github.pablosoage.camgrove.Setting
import io.github.pablosoage.camgrove.Step
import io.github.pablosoage.camgrove.Target
import io.github.pablosoage.camgrove.objects
import io.github.pablosoage.camgrove.request
import io.github.pablosoage.camgrove.text
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

@Composable
private fun NameField(name: String, enabled: Boolean, change: (String) -> Unit) = OutlinedTextField(
    name, change, Modifier.fillMaxWidth(), enabled = enabled, label = { Text(stringResource(R.string.name)) }, singleLine = true,
)

@Composable
private fun SaveAndRemove(old: String?, ready: Boolean, save: String, remove: String) {
    Button({ Home.tell(save); Navigation.back() }, Modifier.fillMaxWidth(), enabled = ready) { Text(stringResource(R.string.save)) }
    if (old != null) {
        TextButton({ Home.tell(remove); Navigation.back() }, Modifier.fillMaxWidth()) {
            Icon(Icons.Rounded.Delete, null)
            Text(stringResource(R.string.remove))
        }
    }
}

@Composable
fun GroupScreen(old: String?) = Page(old ?: stringResource(R.string.new_group)) {
    var name by remember { mutableStateOf(old.orEmpty()) }
    var chosen by remember { mutableStateOf(Home.info.groups[old].orEmpty().toSet()) }
    NameField(name, old == null) { name = it }
    Section(stringResource(R.string.cameras)) {
        Home.info.cameras.forEach { c ->
            val toggle = { chosen = if (c.id in chosen) chosen - c.id else chosen + c.id }
            Line(c.name, onClick = toggle) { Checkbox(c.id in chosen, { toggle() }) }
        }
    }
    SaveAndRemove(
        old, name.isNotBlank() && chosen.isNotEmpty(),
        request("set_group", name.trim(), JSONArray(chosen.toList())), request("set_group", name, JSONArray()),
    )
}

/** All, a group or some cameras. */
@Composable
private fun TargetChips(target: Target, change: (Target) -> Unit) =
    Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp), Arrangement.spacedBy(8.dp)) {
        FilterChip(target == Target.All, { change(Target.All) }, { Text(stringResource(R.string.all)) })
        Home.info.targets.forEach { (t, name) -> FilterChip(target == t, { change(t) }, { Text(name) }) }
        val some = (target as? Target.These)?.cameras.orEmpty()
        Home.info.cameras.forEach { c ->
            FilterChip(c.id in some, {
                val now = if (c.id in some) some - c.id else some + c.id
                change(if (now.isEmpty()) Target.All else Target.These(now))
            }, { Text(c.name) })
        }
    }

/** With one tap, everything as it has to be at night, or when leaving home. */
@Composable
fun ModeScreen(old: String?) = Page(old ?: stringResource(R.string.new_mode)) {
    var name by remember { mutableStateOf(old.orEmpty()) }
    val before = Home.info.modes[old].orEmpty()
    var to by remember { mutableStateOf(before.firstOrNull()?.to ?: Target.All) }
    var wanted by remember { mutableStateOf(before.associate { it.action to it.on }) }
    NameField(name, old == null) { name = it }
    Section(stringResource(R.string.cameras)) { TargetChips(to) { to = it } }
    Section(stringResource(R.string.what_it_does)) {
        Actions.SWITCHES.forEach { action ->
            Line(stringResource(Names.action(action)))
            Row(Modifier.padding(horizontal = 16.dp), Arrangement.spacedBy(8.dp)) {
                listOf(null to R.string.as_it_is, true to R.string.turn_on, false to R.string.turn_off).forEach { (on, text) ->
                    FilterChip(
                        wanted[action] == on, { wanted = if (on == null) wanted - action else wanted + (action to on) },
                        { Text(stringResource(text)) },
                    )
                }
            }
        }
    }
    val steps = wanted.map { (action, on) -> Step(action, on, to).json() }
    SaveAndRemove(
        old, name.isNotBlank() && steps.isNotEmpty(),
        request("set_mode", name.trim(), JSONArray(steps)), request("set_mode", name, JSONArray()),
    )
}

/** If this camera sees this at these hours, those sound. */
@Composable
fun GuardScreen(old: String?) = Page(old ?: stringResource(R.string.new_guard)) {
    val context = LocalContext.current
    var guard by remember {
        mutableStateOf(
            Home.info.guards.firstOrNull { it.name == old }
                ?: Guard("", true, Target.All, listOf(Seen.PEOPLE), 23 * 60 to 7 * 60, listOf(Actions.SIREN), Target.All),
        )
    }
    NameField(guard.name, old == null) { guard = guard.copy(name = it) }
    fun <T> List<T>.toggle(one: T) = if (one in this) this - one else this + one
    Section(stringResource(R.string.guard_when)) {
        Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp), Arrangement.spacedBy(8.dp)) {
            Seen.ORDER.forEach { s ->
                FilterChip(s in guard.seen, { guard = guard.copy(seen = guard.seen.toggle(s)) }, { Text(stringResource(Names.seen(s))) })
            }
        }
        TargetChips(guard.cameras) { guard = guard.copy(cameras = it) }
    }
    Section(stringResource(R.string.guard_hours)) {
        val hours = guard.hours
        SwitchLine(stringResource(R.string.always), hours == null) { guard = guard.copy(hours = if (it) null else 23 * 60 to 7 * 60) }
        if (hours != null) {
            fun pick(now: Int, set: (Int) -> Unit) = TimePickerDialog(context, { _, h, m -> set(h * 60 + m) }, now / 60, now % 60, true).show()
            fun show(minute: Int) = "%02d:%02d".format(minute / 60, minute % 60)
            Line(stringResource(R.string.from), onClick = { pick(hours.first) { guard = guard.copy(hours = it to hours.second) } }) {
                Text(show(hours.first))
            }
            Line(stringResource(R.string.until), onClick = { pick(hours.second) { guard = guard.copy(hours = hours.first to it) } }) {
                Text(show(hours.second))
            }
        }
    }
    Section(stringResource(R.string.guard_then)) {
        Row(Modifier.padding(horizontal = 16.dp), Arrangement.spacedBy(8.dp)) {
            listOf(Actions.SIREN, Actions.SPOTLIGHT, Actions.RECORDING).forEach { a ->
                FilterChip(a in guard.actions, { guard = guard.copy(actions = guard.actions.toggle(a)) }, { Text(stringResource(Names.action(a))) })
            }
        }
        TargetChips(guard.to) { guard = guard.copy(to = it) }
    }
    Text(stringResource(if (Home.hub == null) R.string.guard_phone else R.string.guard_hub))
    SaveAndRemove(
        old, guard.name.isNotBlank() && guard.seen.isNotEmpty() && guard.actions.isNotEmpty(),
        request("set_guard", guard.json()), request("remove_guard", guard.name),
    )
}

/** Everything that the camera has, in one page. What it does not have is not here. */
@Composable
fun CameraSettingsScreen(camera: String) = Page(Home.info.name(camera)) {
    val context = LocalContext.current
    var settings by remember { mutableStateOf<List<Setting>?>(null) }
    var look by remember { mutableIntStateOf(0) }
    var page by rememberSaveable { mutableStateOf("general") }
    val here = Home.info.cameras.firstOrNull { it.id == camera } ?: return@Page
    val device = Home.info.devices.firstOrNull { it.id == here.device }
    LaunchedEffect(look) {
        val answer = Home.ask(request("settings", camera))
        settings = (answer.value as? JSONArray)?.takeIf { answer.kind == "settings" }?.objects()?.map(Setting::parse).orEmpty()
        answer.problem?.let { context.say(Names.problem(it)) }
    }
    fun set(s: Setting, value: String) {
        settings = settings?.map { if (it.id == s.id) it.copy(value = value) else it }
        Home.scope.launch {
            Home.ask(request("set", camera, s.id, value)).problem?.let {
                context.say(Names.problem(it))
                look++
            }
        }
    }
    val pages = buildList {
        addAll(listOf("general", "image", "light", "recording"))
        if (device?.recorder == false) addAll(listOf("notices", "clock", "network"))
        add("more")
    }
    Pages(pages, page) { page = it }
    if (page == "general") {
        Section {
            Line(
                stringResource(R.string.section_detection), icon = Icons.Rounded.CenterFocusStrong,
                detail = stringResource(R.string.when_it_alerts), onClick = { Navigation.go(Place.Detection(camera)) },
            )
        }
        Section(stringResource(R.string.section_alarms)) {
            Actions.SWITCHES.forEach { a ->
                val on = Home.switches[camera]?.get(a) ?: return@forEach
                val detail = if (Home.lets(here.device, a)) null else stringResource(R.string.general_off)
                SwitchLine(stringResource(Names.action(a)), on, detail) {
                    Home.scope.launch { context.sayProblems(Home.act(a, it, Target.These(listOf(camera)))) }
                }
            }
        }
        Health(camera)
    }
    if (page == "image") Qualities(camera)
    if (settings == null) LinearProgressIndicator(Modifier.fillMaxWidth())
    // Those of the detectors have a page of their own.
    val theirs = if (page == "general") "alerts" else page
    settings.orEmpty().filter { it.section != "detector" && it.page == theirs }.groupBy { it.section }.forEach { (section, all) ->
        Section(stringResource(Names.section(section))) {
            About(section)
            all.forEach { s -> SettingLine(s) { set(s, it) } }
        }
    }
    if (page == "image") HiddenAreas(camera)
    if (page == "more") {
        Extras(camera, here.device)
        Section { Line(stringResource(R.string.advanced), onClick = { Navigation.go(Place.Documents(camera)) }) }
    }
    if (page == "general" && Home.info.mail) {
        var asked by remember { mutableStateOf(false) }
        Section { Line(stringResource(R.string.mail_here), detail = stringResource(R.string.mail_here_detail), onClick = { asked = true }) }
        if (asked) {
            val text = stringResource(R.string.mail_here)
            Confirm("$text: ${here.name}?", text, { asked = false }) {
                Home.scope.launch {
                    val problem = Home.ask(request("mail_here", camera)).problem
                    context.say(problem?.let { Names.problem(it) } ?: R.string.done)
                    Home.refresh()
                }
            }
        }
    }
    if (page == "general" && device?.recorder == true) {
        Section {
            Line(
                stringResource(R.string.belongs, device.name), icon = Icons.Rounded.Dns,
                onClick = { Navigation.go(Place.Device(device.id)) },
            ) { Text(stringResource(R.string.manage)) }
        }
    }
    if (device != null && !device.recorder) Machine(device, page)
}

/** The names of the pages, to go from one to another. All of them are in sight. */
@Composable
fun Pages(all: List<String>, now: String, go: (String) -> Unit) = FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
    all.forEach { p -> FilterChip(p == now, { go(p) }, { Text(stringResource(Names.page(p))) }) }
}

/** What has to be known of a section. */
@Composable
fun About(section: String) {
    val text = Names.about(section) ?: return
    Text(stringResource(text), Modifier.padding(horizontal = 16.dp), style = MaterialTheme.typography.bodySmall)
}

@Composable
fun SettingLine(s: Setting, change: (String) -> Unit) {
    val name = stringResource(Names.setting(s.id))
    when (s.kind) {
        "on_off" -> SwitchLine(name, s.value == "1") { change(if (it) "1" else "0") }
        "range" -> RangeLine(name, s.value.toIntOrNull() ?: 0, s.range) { change("$it") }
        "choice" -> Choice(name, s.choices.map { it to (Names.choice(it)?.let { c -> stringResource(c) } ?: it) }, s.value, change)
        else -> {
            var editing by remember { mutableStateOf(false) }
            val secret = s.kind == "secret"
            Line(name, onClick = { editing = true }) { Text(if (secret) "••••••" else s.value, Modifier.widthIn(max = 200.dp)) }
            if (editing) {
                AskText(
                    name, s.value, { editing = false }, numbers = s.range.takeIf { s.kind == "number" }, secret = secret,
                    empty = s.id != "name", done = change,
                )
            }
        }
    }
}

/** A number that is sent when the finger leaves it. */
@Composable
fun RangeLine(name: String, now: Int, range: IntRange, change: (Int) -> Unit) {
    var at by remember(now) { mutableFloatStateOf(now.toFloat()) }
    Line(name) { Text("${at.toInt()}") }
    Slider(
        at, { at = it }, Modifier.padding(horizontal = 16.dp),
        valueRange = range.first.toFloat()..range.last.toFloat(), onValueChangeFinished = { change(at.toInt()) },
    )
}

@Composable
private fun <T> Choice(name: String, all: List<Pair<T, String>>, now: T, change: (T) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Line(name, onClick = { open = true }) {
        Text(all.firstOrNull { it.first == now }?.second ?: "")
        DropdownMenu(open, { open = false }) {
            all.forEach { (value, text) -> DropdownMenuItem({ Text(text) }, { open = false; if (value != now) change(value) }) }
        }
    }
}

/** How it records, and how it is seen when there is little network. */
@Composable
private fun Qualities(camera: String) {
    val context = LocalContext.current
    var now by remember { mutableStateOf<Map<String, Encoding>>(emptyMap()) }
    var able by remember { mutableStateOf<Map<String, List<Encoding>>>(emptyMap()) }
    var look by remember { mutableIntStateOf(0) }
    LaunchedEffect(look) {
        val answer = Home.ask(request("encodings", camera))
        val set = answer.value as? JSONObject ?: return@LaunchedEffect
        if (answer.kind != "encodings") return@LaunchedEffect
        now = listOf("main", "sub").filter { !set.isNull(it) }.associateWith { Encoding.parse(set.getJSONObject(it)) }
        val can = Home.ask(request("qualities", camera))
        if (can.kind == "qualities") {
            val both = can.value as JSONArray
            able = listOf("main", "sub").withIndex().associate { (i, q) -> q to both.getJSONArray(i).objects().map(Encoding::parse) }
        }
    }
    now.forEach { (which, e) ->
        val all = able[which].orEmpty()
        fun set(to: Encoding) {
            // Not every size goes with every speed: the closest one that does.
            val best = all.filter { it.width == to.width && it.height == to.height }
                .minByOrNull { kotlin.math.abs(it.fps - to.fps) * 1000 + kotlin.math.abs(it.kbps - to.kbps) } ?: return
            val whole = best.copy(codec = e.codec, audio = e.audio)
            now = now + (which to whole)
            Home.scope.launch {
                Home.ask(request("set_quality", camera, which, whole.json())).problem?.let { context.say(Names.problem(it)) }
                look++
            }
        }
        Section(stringResource(if (which == "main") R.string.quality_main else R.string.quality_sub)) {
            val size = e.width to e.height
            val sizes = (all.map { it.width to it.height } + size).distinct()
            Choice(stringResource(R.string.size), sizes.map { it to "${it.first}×${it.second}" }, size) { (w, h) -> set(e.copy(width = w, height = h)) }
            val same = all.filter { it.width == e.width && it.height == e.height }
            val speeds = (same.map { it.fps } + e.fps).distinct().sortedDescending()
            Choice(stringResource(R.string.speed), speeds.map { it to "$it fps" }, e.fps) { set(e.copy(fps = it)) }
            val rates = (same.map { it.kbps } + e.kbps).distinct().sortedDescending()
            Choice(stringResource(R.string.bitrate), rates.map { it to "%.1f Mbit/s".format(it / 1000.0) }, e.kbps) { set(e.copy(kbps = it)) }
        }
    }
    if (now.isNotEmpty()) Text(stringResource(R.string.quality_real))
}

@Composable
private fun Health(camera: String) {
    var health by remember { mutableStateOf<JSONObject?>(null) }
    LaunchedEffect(camera) { health = Home.ask(request("health", camera)).takeIf { it.kind == "health" }?.value as? JSONObject }
    val h = health ?: return
    val lines = buildList {
        h.text("battery")?.let { add(R.string.battery to "$it %" + if (h.optBoolean("charging")) " ⚡" else "") }
        h.text("wifi")?.toInt()?.let { add(R.string.wifi to if (it < 0) "$it dBm" else "$it / 4") }
        h.optJSONArray("disk")?.let { add(R.string.disk to "%d / %d GB".format(it.getLong(1) / 1000, it.getLong(0) / 1000)) }
        h.text("update")?.let { add(R.string.firmware to stringResource(if (it == "true") R.string.firmware_new else R.string.up_to_date)) }
    }
    if (lines.isNotEmpty()) Section(stringResource(R.string.health)) { lines.forEach { (name, value) -> Line(stringResource(name)) { Text(value) } } }
}
