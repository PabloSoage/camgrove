package io.github.pablosoage.camgrove.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitHorizontalTouchSlopOrCancellation
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import io.github.pablosoage.camgrove.Home
import io.github.pablosoage.camgrove.Names
import io.github.pablosoage.camgrove.R
import io.github.pablosoage.camgrove.objects
import io.github.pablosoage.camgrove.request
import io.github.pablosoage.camgrove.strings
import java.time.DayOfWeek
import java.time.format.TextStyle
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

/** The settings as the camera keeps them. */
@Composable
fun DocumentsScreen(camera: String) = Page(stringResource(R.string.advanced)) {
    val names by produceState<List<String>?>(null, camera) {
        value = (Home.ask(request("documents", camera)).value as? JSONArray)?.strings().orEmpty()
    }
    Text(stringResource(R.string.advanced_about))
    val all = names ?: return@Page LinearProgressIndicator(Modifier.fillMaxWidth())
    Section {
        all.forEach {
            val name = it.removeSuffix("*")
            Line(
                stringResource(Names.document(name)), detail = if (name == it) null else stringResource(R.string.only_read),
                onClick = { Navigation.go(Place.Document(camera, name, name == it)) },
            )
        }
    }
}

private data class Field(val path: String, val value: String) {
    val name get() = path.substringAfterLast('/')
    val secret get() = name.contains("password", true) || name.equals("key", true)
    val parent get() = path.substringBeforeLast('/', "")
}

/** With a wrong value in these, nobody finds the camera any more. */
private val DELICATE = setOf("wifi", "network")

@Composable
fun DocumentScreen(camera: String, name: String, canWrite: Boolean) = Page(stringResource(Names.document(name)), scroll = false) {
    val context = LocalContext.current
    var fields by remember { mutableStateOf<List<Field>?>(null) }
    var look by remember { mutableIntStateOf(0) }
    var editing by remember { mutableStateOf<Field?>(null) }
    var doubt by remember { mutableStateOf<Field?>(null) }
    LaunchedEffect(look) {
        val answer = Home.ask(request("document", camera, name))
        answer.problem?.let { context.say(Names.problem(it)) }
        fields = (answer.value as? JSONArray)?.objects()?.map { Field(it.getString("path"), it.getString("value")) }.orEmpty()
    }
    fun save(field: Field) {
        fields = fields?.map { if (it.path == field.path) field else it }
        Home.scope.launch {
            val one = JSONArray().put(JSONObject().put("path", field.path).put("value", field.value))
            Home.ask(request("set_document", camera, name, one)).problem?.let { context.say(Names.problem(it)) }
            // As the camera has left it.
            look++
        }
    }
    val change = { field: Field -> if (name in DELICATE) doubt = field else save(field) }
    val all = fields ?: return@Page LinearProgressIndicator(Modifier.fillMaxWidth())
    LazyColumn {
        items(all.filter { it.name != "channelId" }, { it.path }) { f ->
            val where = f.parent.substringAfter('/', "").ifEmpty { null }
            val grid = columns(f, all)
            when {
                grid != null -> Grid(camera, f, grid, canWrite, change)
                canWrite && f.name.contains("enable", true) && f.value in listOf("0", "1") ->
                    SwitchLine(f.name, f.value == "1", where) { change(f.copy(value = if (it) "1" else "0")) }
                else -> Line(f.name, detail = where, onClick = { editing = f }.takeIf { canWrite }) {
                    Text(if (f.secret && f.value.isNotEmpty()) "••••••" else f.value.take(24))
                }
            }
        }
    }
    editing?.let { f ->
        var text by remember(f) { mutableStateOf(if (f.secret) "" else f.value) }
        AlertDialog(
            onDismissRequest = { editing = null },
            title = { Text(f.name) },
            text = { OutlinedTextField(text, { text = it }) },
            confirmButton = { Button({ editing = null; change(f.copy(value = text.trim())) }) { Text(stringResource(R.string.save)) } },
            dismissButton = { TextButton({ editing = null }) { Text(stringResource(R.string.cancel)) } },
        )
    }
    doubt?.let { f ->
        Confirm(stringResource(R.string.may_be_lost), stringResource(R.string.save), { doubt = null }) { save(f) }
    }
}

/** How many columns has a table of zeros and ones: hours of a week, or a zone of the picture. */
private fun columns(f: Field, all: List<Field>): Int? {
    if (f.value.length < 48 || f.value.any { it != '0' && it != '1' }) return null
    if (f.value.length == 7 * 24) return 24
    val columns = all.firstOrNull { it.parent == f.parent && it.name == "columns" }?.value?.toIntOrNull() ?: return null
    return columns.takeIf { it in 8..256 && f.value.length % it == 0 }
}

/** The hours of a week, `1` or `0`. */
@Composable
fun Hours(hours: String, change: (String) -> Unit) = Grid("", Field("hours", hours), 24, true) { change(it.value) }

/** The first square that is touched says whether to mark or to clear the others. */
@Composable
private fun Grid(camera: String, field: Field, columns: Int, canWrite: Boolean, change: (Field) -> Unit) {
    val cells = remember(field.value) { mutableStateListOf(*field.value.map { it == '1' }.toTypedArray()) }
    val rows = cells.size / columns
    val week = rows == 7
    val photo by produceState<ImageBitmap?>(null, week) { if (!week) value = Home.photos[camera] }
    fun save() = change(field.copy(value = cells.joinToString("") { if (it) "1" else "0" }))
    val (on, line) = MaterialTheme.colorScheme.primary to MaterialTheme.colorScheme.outlineVariant
    if ('/' in field.path) {
        Text(field.path.substringAfter('/'), Modifier.padding(16.dp, 12.dp, 16.dp, 4.dp), style = MaterialTheme.typography.titleSmall)
    }
    if (canWrite) Text(stringResource(R.string.grid_about), Modifier.padding(horizontal = 16.dp), style = MaterialTheme.typography.bodySmall)
    Row(Modifier.padding(horizontal = 16.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        if (week) {
            Column7 { day -> Text(day, style = MaterialTheme.typography.labelMedium) }
        }
        Box(Modifier.weight(1f).aspectRatio(if (week) 24f / 14f else 16f / 9f)) {
            photo?.let { Image(it, null, Modifier.matchParentSize(), contentScale = ContentScale.FillBounds) }
            Canvas(
                Modifier.matchParentSize().pointerInput(field.value, canWrite) {
                    if (!canWrite) return@pointerInput
                    awaitEachGesture {
                        fun at(p: Offset): Int {
                            val x = (p.x / size.width * columns).toInt().coerceIn(0, columns - 1)
                            return (p.y / size.height * rows).toInt().coerceIn(0, rows - 1) * columns + x
                        }
                        val down = awaitFirstDown()
                        var last = at(down.position)
                        // Up and down is to move the page. Here, only a touch, or to the sides.
                        if (awaitHorizontalTouchSlopOrCancellation(down.id) { change, _ -> change.consume() } == null) {
                            val up = currentEvent.changes.firstOrNull { it.id == down.id }
                            if (up == null || up.pressed || up.isConsumed) return@awaitEachGesture
                        }
                        val mark = !cells[last]
                        // In a zone the squares are smaller than a finger.
                        val around = if (week) 0 else 2
                        fun put(x: Int, y: Int) {
                            for (j in maxOf(y - around, 0)..minOf(y + around, rows - 1)) {
                                for (i in maxOf(x - around, 0)..minOf(x + around, columns - 1)) cells[j * columns + i] = mark
                            }
                        }
                        put(last % columns, last / columns)
                        while (currentEvent.changes.any { it.id == down.id && it.pressed }) {
                            val now = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                            // All that is between: a fast finger skips squares.
                            val to = at(now.position)
                            val steps = maxOf(kotlin.math.abs(to % columns - last % columns), kotlin.math.abs(to / columns - last / columns))
                            for (i in 1..steps) {
                                put(
                                    last % columns + (to % columns - last % columns) * i / steps,
                                    last / columns + (to / columns - last / columns) * i / steps,
                                )
                            }
                            last = to
                            now.consume()
                            if (!now.pressed) break
                        }
                        save()
                    }
                },
            ) {
                val cell = Size(size.width / columns, size.height / rows)
                cells.forEachIndexed { i, marked ->
                    if (marked) drawRect(on.copy(alpha = if (week) 1f else 0.45f), Offset(i % columns * cell.width, i / columns * cell.height), cell)
                }
                val (across, down) = if (week) 24 to 7 else 16 to 9
                for (x in 0..across) drawLine(line, Offset(size.width * x / across, 0f), Offset(size.width * x / across, size.height))
                for (y in 0..down) drawLine(line, Offset(0f, size.height * y / down), Offset(size.width, size.height * y / down))
            }
        }
    }
    if (week) {
        Row(Modifier.fillMaxWidth().padding(start = 52.dp, end = 16.dp), Arrangement.SpaceBetween) {
            listOf("0 h", "6 h", "12 h", "18 h", "24 h").forEach { Text(it, style = MaterialTheme.typography.labelSmall) }
        }
    }
    if (canWrite) {
        Row(Modifier.padding(horizontal = 16.dp), Arrangement.spacedBy(8.dp)) {
            TextButton({ cells.indices.forEach { cells[it] = true }; save() }) { Text(stringResource(R.string.mark_all)) }
            TextButton({ cells.indices.forEach { cells[it] = false }; save() }) { Text(stringResource(R.string.mark_none)) }
        }
    }
}

/** The days, from Sunday as the cameras do, each as high as its row. */
@Composable
private fun Column7(day: @Composable (String) -> Unit) = androidx.compose.foundation.layout.Column(Modifier.padding(end = 8.dp)) {
    val locale = LocalConfiguration.current.locales[0]
    (0..6).forEach {
        val name = DayOfWeek.of((it + 6) % 7 + 1).getDisplayName(TextStyle.SHORT, locale)
        Box(Modifier.heightIn(min = 26.dp), contentAlignment = Alignment.Center) { day(name) }
    }
}

/** What some cameras have and most do not: chimes, a place to go back to, and the scenes of a hub. */
@Composable
fun Extras(camera: String, device: String) {
    val context = LocalContext.current
    var look by remember { mutableIntStateOf(0) }
    var chimes by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var watch by remember { mutableStateOf<Pair<Boolean, Int>?>(null) }
    var scenes by remember { mutableStateOf<JSONArray?>(null) }
    LaunchedEffect(look) {
        chimes = Home.ask(request("chimes", camera)).takeIf { it.kind == "chimes" }?.let { (it.value as JSONArray).objects() }.orEmpty()
        watch = Home.ask(request("watch_point", camera)).takeIf { it.kind == "watch_point" }?.let {
            (it.value as JSONArray).run { getBoolean(0) to getInt(1) }
        }
        scenes = Home.ask(request("scenes", device)).takeIf { it.kind == "scenes" }?.value as? JSONArray
    }
    fun order(request: String) = Home.scope.launch {
        Home.ask(request).problem?.let { context.say(Names.problem(it)) }
        look++
    }
    watch?.let { (on, seconds) ->
        fun set(on: Boolean, seconds: Int, here: Boolean) = order(
            JSONObject().put(
                "set_watch_point",
                JSONObject().put("camera", camera).put("on", on).put("seconds", seconds).put("here", here),
            ).toString(),
        )
        Section(stringResource(R.string.move)) {
            SwitchLine(stringResource(R.string.watch_point), on) { set(it, seconds, false) }
            if (on) RangeLine(stringResource(R.string.watch_point_seconds), seconds, 10..300) { set(true, it, false) }
            Line(stringResource(R.string.watch_point_here), onClick = { set(true, seconds, true); context.say(R.string.done) })
        }
    }
    chimes.forEach { c ->
        val id = c.getInt("id")
        fun set(change: JSONObject.() -> Unit) = order(request("set_chime", camera, JSONObject(c.toString()).apply(change)))
        Section("${stringResource(R.string.chimes)}: ${c.getString("name")}") {
            RangeLine(stringResource(R.string.chime_volume), c.getInt("volume"), 0..4) { set { put("volume", it) } }
            SwitchLine(stringResource(R.string.chime_led), c.getBoolean("led")) { set { put("led", it) } }
            val sounds = c.getJSONArray("sounds")
            (0 until sounds.length()).forEach { i ->
                val sound = sounds.getJSONArray(i)
                SwitchLine(stringResource(Names.seen(sound.getString(0))), sound.getBoolean(1)) {
                    set { getJSONArray("sounds").getJSONArray(i).put(1, it) }
                }
            }
            Line(stringResource(R.string.chime_ring), onClick = { order(request("ring", camera, id, 1)) })
            Line(stringResource(R.string.chime_silence), onClick = { order(request("silence_chime", camera, id, 3600)); context.say(R.string.done) })
        }
    }
    scenes?.let { all ->
        val now = if (all.isNull(0)) null else all.getInt(0)
        val list = all.getJSONArray(1)
        val options = listOf(null to stringResource(R.string.no_scene)) +
            (0 until list.length()).map { list.getJSONArray(it) }.map { it.getInt(0) to it.getString(1) }
        Section(stringResource(R.string.scenes)) {
            options.forEach { (id, name) ->
                val put = { order(request("set_scene", device, id ?: JSONObject.NULL)); Unit }
                Line(name, onClick = put) { RadioButton(id == now, put) }
            }
        }
    }
}

/** Who can enter a camera with its password. */
@Composable
fun UsersScreen(device: String) = Page(stringResource(R.string.users)) {
    val context = LocalContext.current
    var look by remember { mutableIntStateOf(0) }
    var users by remember { mutableStateOf<List<JSONObject>?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    var removing by remember { mutableStateOf<String?>(null) }
    var renewing by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(look) {
        val answer = Home.ask(request("users", device))
        problem = answer.problem
        users = (answer.value as? JSONArray)?.takeIf { answer.kind == "users" }?.objects().orEmpty()
    }
    fun change(what: JSONObject) = Home.scope.launch {
        context.say(Home.ask(request("change_user", device, what)).problem?.let { Names.problem(it) } ?: R.string.done)
        look++
    }
    problem?.let { Text(stringResource(Names.problem(it))) }
    if (users == null) Text(stringResource(R.string.searching))
    if (!users.isNullOrEmpty()) Section {
        users.orEmpty().forEach { u ->
            val name = u.getString("name")
            val what = stringResource(if (u.getBoolean("admin")) R.string.user_admin else R.string.user_looks)
            Line(name, detail = what, onClick = { renewing = name }) {
                IconButton({ removing = name }) { Icon(Icons.Rounded.Delete, stringResource(R.string.remove)) }
            }
        }
    }
    removing?.let { name ->
        Confirm("${stringResource(R.string.remove)}: $name?", stringResource(R.string.remove), { removing = null }) {
            change(JSONObject().put("remove", name))
        }
    }
    renewing?.let { name ->
        AskText("${stringResource(R.string.new_password)}: $name", close = { renewing = null }) {
            change(JSONObject().put("password", JSONArray(listOf(name, it))))
        }
    }
    if (problem != null || users == null) return@Page
    var name by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var admin by remember { mutableStateOf(false) }
    Section(stringResource(R.string.new_user)) {
        val wide = Modifier.fillMaxWidth().padding(horizontal = 16.dp)
        OutlinedTextField(name, { name = it }, wide, label = { Text(stringResource(R.string.user)) }, singleLine = true)
        OutlinedTextField(
            password, { password = it }, wide, label = { Text(stringResource(R.string.password)) }, singleLine = true,
            visualTransformation = PasswordVisualTransformation(),
        )
        SwitchLine(stringResource(R.string.user_admin), admin) { admin = it }
        TextButton(
            {
                val user = JSONObject().put("name", name.trim()).put("admin", admin)
                change(JSONObject().put("add", JSONArray(listOf(user, password))))
                name = ""
                password = ""
            },
            wide, enabled = name.isNotBlank() && password.isNotEmpty(),
        ) { Text(stringResource(R.string.add)) }
    }
}
