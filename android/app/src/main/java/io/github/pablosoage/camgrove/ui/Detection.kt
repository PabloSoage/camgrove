package io.github.pablosoage.camgrove.ui

import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.Checkbox
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import io.github.pablosoage.camgrove.Home
import io.github.pablosoage.camgrove.Names
import io.github.pablosoage.camgrove.R
import io.github.pablosoage.camgrove.Seen
import io.github.pablosoage.camgrove.Target
import io.github.pablosoage.camgrove.objects
import io.github.pablosoage.camgrove.request
import kotlin.math.roundToInt
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.json.JSONArray
import org.json.JSONObject

private fun JSONObject.with(change: JSONObject.() -> Unit) = JSONObject(toString()).apply(change)

/** What a camera looks for, where, and when it does something about it. */
@Composable
fun DetectionScreen(camera: String) = Page("${stringResource(R.string.section_detection)} · ${Home.info.name(camera)}") {
    val context = LocalContext.current
    var look by remember { mutableIntStateOf(0) }
    var all by remember { mutableStateOf<List<JSONObject>?>(null) }
    var first by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var plans by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var kind by remember { mutableStateOf(Seen.MOTION) }
    var copying by remember { mutableStateOf(false) }
    // One after another: the last one is the one that stays.
    val turn = remember { Mutex() }
    val photo by produceState<ImageBitmap?>(Home.photos[camera], camera) {
        Home.photo(camera, main = false)?.let { Home.decode(it, 1280) }?.let { value = it.asImageBitmap() }
    }
    LaunchedEffect(look) {
        val answer = Home.ask(request("detectors", camera))
        answer.problem?.let { context.say(Names.problem(it)) }
        val found = (answer.value as? JSONArray)?.takeIf { answer.kind == "detectors" }?.objects().orEmpty()
        if (first.isEmpty()) first = found
        all = found
        val times = Home.ask(request("plans", camera))
        plans = (times.value as? JSONArray)?.takeIf { times.kind == "plans" }?.objects().orEmpty()
    }
    fun send(name: String, what: JSONObject) = Home.scope.launch {
        turn.withLock { Home.ask(request(name, camera, what)).problem }?.let {
            context.say(Names.problem(it))
            look++
        }
    }
    val detectors = all ?: return@Page LinearProgressIndicator(Modifier.fillMaxWidth())
    if (detectors.isEmpty()) return@Page Text(stringResource(R.string.no_detectors))
    fun change(which: JSONObject, change: JSONObject.() -> Unit) {
        val new = which.with(change)
        all = detectors.map { if (it === which) new else it }
        send("set_detector", new)
    }
    // How much it takes for each thing, and for how long: what is most changed, all together.
    Section(stringResource(R.string.when_it_alerts)) {
        listOf(R.string.sensitivity to R.string.sensitivity_detail, R.string.alarm_delay to R.string.alarm_delay_detail).forEach { (name, detail) ->
            Text(
                "${stringResource(name)}: ${stringResource(detail)}", Modifier.padding(horizontal = 16.dp, vertical = 2.dp),
                style = MaterialTheme.typography.bodySmall,
            )
        }
        detectors.forEach { d ->
            val what = d.getString("kind")
            Text(
                stringResource(Names.kind(what)), Modifier.padding(16.dp, 12.dp, 16.dp, 0.dp),
                style = MaterialTheme.typography.titleMedium, color = MaterialTheme.colorScheme.primary,
            )
            val least = if (what == Seen.MOTION) 1 else 0
            RangeLine(stringResource(R.string.sensitivity), d.getInt("sensitivity"), least..d.getInt("most")) { change(d) { put("sensitivity", it) } }
            if (d.isNull("seconds")) {
                Text(stringResource(R.string.motion_no_delay), Modifier.padding(horizontal = 16.dp), style = MaterialTheme.typography.bodySmall)
            } else {
                RangeLine(stringResource(R.string.alarm_delay), d.getInt("seconds"), 0..8) { change(d) { put("seconds", it) } }
            }
        }
    }
    Text(stringResource(R.string.where_and_when), style = MaterialTheme.typography.titleMedium)
    Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
        detectors.map { it.getString("kind") }.forEach { k ->
            FilterChip(k == kind, { kind = k }, { Text(stringResource(Names.kind(k))) })
        }
    }
    val now = detectors.firstOrNull { it.getString("kind") == kind } ?: detectors[0]
    fun set(change: JSONObject.() -> Unit) = change(now, change)
    if (!now.isNull("zone")) {
        val zone = now.getJSONObject("zone")
        val before = first.firstOrNull { it.getString("kind") == kind }?.optJSONObject("zone")?.getString("cells")
        Section(stringResource(R.string.where_it_looks)) {
            Zone(photo, zone, now.optJSONObject("sizes"), before) { cells ->
                set { getJSONObject("zone").put("cells", cells) }
            }
        }
    }
    now.optJSONObject("sizes")?.let { sizes ->
        Section(stringResource(R.string.how_it_looks)) {
            listOf("min" to R.string.smallest, "max" to R.string.largest).forEach { (end, title) ->
                listOf(R.string.wide, R.string.high).forEachIndexed { i, side ->
                    val name = "${stringResource(title)}: ${stringResource(side).lowercase()}"
                    RangeLine(name, sizes.getJSONArray(end).getInt(i) / 10, 0..100) {
                        set { getJSONObject("sizes").getJSONArray(end).put(i, it * 10) }
                    }
                }
            }
        }
    }
    val ours = plans.filter { p -> p.getString("kind").let { it == kind || (kind == Seen.MOTION && it == "always") } }
    if (ours.isNotEmpty()) {
        Section(stringResource(R.string.when_it_acts)) {
            ours.forEach { p ->
                val task = p.getString("task")
                PlanLine(p, Home.switches[camera]?.get(task) ?: true) { hours ->
                    val new = p.with { put("hours", hours) }
                    plans = plans.map { if (it === p) new else it }
                    send("set_plan", new)
                }
            }
        }
    }
    if (Home.info.cameras.any { it.id != camera && it.online }) {
        FilledTonalButton({ copying = true }, Modifier.fillMaxWidth()) { Text(stringResource(R.string.copy_detection)) }
    }
    if (copying) CopyDialog(camera) { copying = false }
}

@Composable
private fun PlanLine(plan: JSONObject, on: Boolean, change: (String) -> Unit) {
    val hours = plan.getString("hours")
    var open by remember { mutableStateOf(false) }
    val now = when {
        open -> R.string.own_hours
        hours.all { it == '1' } -> R.string.always
        hours.all { it == '0' } -> R.string.never
        else -> R.string.own_hours
    }
    val title = stringResource(Names.plan(plan.getString("task"), plan.getString("kind")))
    Line(title, detail = if (on) null else stringResource(R.string.plan_off))
    Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp), Arrangement.spacedBy(8.dp)) {
        listOf(R.string.never, R.string.always, R.string.own_hours).forEach { one ->
            FilterChip(now == one, {
                open = one == R.string.own_hours
                if (one == R.string.never) change("0".repeat(7 * 24))
                if (one == R.string.always) change("1".repeat(7 * 24))
            }, { Text(stringResource(one)) })
        }
    }
    if (now == R.string.own_hours) {
        Hours(hours) {
            open = true
            change(it)
        }
    }
}

/** The picture of the camera, with what does not count in the dark, to be painted with a finger. */
@Composable
private fun Zone(
    photo: ImageBitmap?,
    zone: JSONObject,
    sizes: JSONObject?,
    before: String?,
    change: (String) -> Unit,
) {
    val (columns, rows) = zone.getInt("columns") to zone.getInt("rows")
    val old = zone.getString("cells")
    val cells = remember(old) { old.toCharArray() }
    var painted by remember { mutableIntStateOf(0) }
    // Nothing until it is chosen: whoever only goes down the page would leave the camera blind there.
    var clearing by remember { mutableStateOf<Boolean?>(null) }
    val ratio = photo?.let { it.width.toFloat() / it.height } ?: (16f / 9f)
    val accent = MaterialTheme.colorScheme.primary
    Box(Modifier.fillMaxWidth().padding(vertical = 8.dp).aspectRatio(ratio).clipToBounds()) {
        photo?.let { Image(it, null, Modifier.matchParentSize(), contentScale = ContentScale.FillBounds) }
        // One picture for all: squares side by side that let see through would have lines between them.
        val dark = remember(old, painted) {
            val colors = IntArray(cells.size) { if (cells[it] == '0') 0xb0000000.toInt() else 0 }
            Bitmap.createBitmap(colors, columns, rows, Bitmap.Config.ARGB_8888).asImageBitmap()
        }
        Canvas(
            Modifier.matchParentSize().pointerInput(old, clearing) {
                val to = if (clearing ?: return@pointerInput) '0' else '1'
                val brush = size.width / 18f
                fun paint(from: Offset, until: Offset) {
                    val way = until - from
                    val long = way.getDistanceSquared().coerceAtLeast(1e-6f)
                    for (i in cells.indices) {
                        val middle = Offset((i % columns + 0.5f) * size.width / columns, (i / columns + 0.5f) * size.height / rows)
                        val off = middle - from
                        val part = ((off.x * way.x + off.y * way.y) / long).coerceIn(0f, 1f)
                        if ((off - way * part).getDistance() <= brush) cells[i] = to
                    }
                    painted++
                }
                awaitEachGesture {
                    val down = awaitFirstDown()
                    down.consume()
                    var last = down.position
                    paint(last, last)
                    while (true) {
                        val next = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                        paint(last, next.position)
                        last = next.position
                        next.consume()
                        if (!next.pressed) break
                    }
                    val new = String(cells)
                    if (new != old) change(new)
                }
            },
        ) {
            drawImage(
                dark, dstSize = IntSize(size.width.roundToInt(), size.height.roundToInt()), filterQuality = FilterQuality.None,
            )
            listOf("min" to accent, "max" to Color.White).forEach { (end, color) ->
                val (w, h) = sizes?.getJSONArray(end)?.let { it.getInt(0) to it.getInt(1) } ?: return@forEach
                if (w == 0 && h == 0) return@forEach
                // The one that is not said is any.
                val part = { n: Int -> if (n == 0) 1f else n / 1000f }
                val box = Size(size.width * part(w), size.height * part(h))
                drawRect(color, Offset((size.width - box.width) / 2, (size.height - box.height) / 2), box, style = Stroke(2.dp.toPx()))
            }
        }
    }
    Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp), Arrangement.spacedBy(8.dp)) {
        FilterChip(clearing == false, { clearing = if (clearing == false) null else false }, { Text(stringResource(R.string.zone_mark)) })
        FilterChip(clearing == true, { clearing = if (clearing == true) null else true }, { Text(stringResource(R.string.zone_clear)) })
        TextButton({ change("1".repeat(cells.size)) }) { Text(stringResource(R.string.mark_all)) }
        TextButton({ change("0".repeat(cells.size)) }) { Text(stringResource(R.string.mark_none)) }
        if (before != null && before != old) TextButton({ change(before) }) { Text(stringResource(R.string.as_it_was)) }
    }
    Text(stringResource(R.string.zone_about), Modifier.padding(16.dp, 4.dp), style = MaterialTheme.typography.bodySmall)
}

@Composable
private fun CopyDialog(camera: String, close: () -> Unit) {
    val context = LocalContext.current
    val others = Home.info.cameras.filter { it.id != camera && it.online }
    var chosen by remember { mutableStateOf(emptySet<String>()) }
    val good = stringResource(R.string.copied)
    AlertDialog(
        onDismissRequest = close,
        title = { Text(stringResource(R.string.copy_detection)) },
        text = {
            androidx.compose.foundation.lazy.LazyColumn {
                item { Text(stringResource(R.string.copy_detection_detail)) }
                items(others.size) { i ->
                    val c = others[i]
                    val toggle = { chosen = if (c.id in chosen) chosen - c.id else chosen + c.id }
                    Line(c.name, onClick = toggle) { Checkbox(c.id in chosen, { toggle() }) }
                }
            }
        },
        confirmButton = {
            Button(
                {
                    close()
                    Home.scope.launch { context.sayProblems(Home.copyDetection(camera, Target.These(chosen.toList())), good) }
                },
                enabled = chosen.isNotEmpty(),
            ) { Text(stringResource(R.string.copy_detection)) }
        },
        dismissButton = { TextButton(close) { Text(stringResource(R.string.cancel)) } },
    )
}
