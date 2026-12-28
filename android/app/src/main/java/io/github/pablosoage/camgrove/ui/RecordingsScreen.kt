package io.github.pablosoage.camgrove.ui

import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.DirectionsRun
import androidx.compose.material.icons.automirrored.rounded.VolumeOff
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.ChevronLeft
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.DirectionsCar
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Movie
import androidx.compose.material.icons.rounded.Notifications
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.Pets
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.material.icons.rounded.Face
import androidx.compose.material.icons.rounded.Inventory2
import androidx.compose.material.icons.rounded.ChildCare
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.pablosoage.camgrove.Gallery
import io.github.pablosoage.camgrove.Home
import io.github.pablosoage.camgrove.Names
import io.github.pablosoage.camgrove.Native
import io.github.pablosoage.camgrove.Playing
import io.github.pablosoage.camgrove.R
import io.github.pablosoage.camgrove.Seen
import io.github.pablosoage.camgrove.View
import io.github.pablosoage.camgrove.request
import io.github.pablosoage.camgrove.strings
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.time.Duration
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.YearMonth
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.time.format.TextStyle
import java.util.Locale

private class Piece(val start: String, val end: String, val seen: List<String>)

private class Day(val events: List<Piece>, val files: List<Piece>, val problem: String? = null)

private val TIME = DateTimeFormatter.ofPattern("HH:mm:ss")

/** As the cameras write it: always with its seconds. */
private val MOMENT = DateTimeFormatter.ofPattern("yyyy-MM-dd'T'HH:mm:ss", Locale.ROOT)

private fun time(moment: String) = LocalDateTime.parse(moment).format(TIME)

/** The drawing and the colour of what was seen: the same ones in every app. */
@Composable
private fun Drawing(what: String?, size: Dp = 24.dp) {
    val weak = MaterialTheme.colorScheme.onSurfaceVariant
    val (drawing, color) = when (what) {
        Seen.PEOPLE -> Icons.Rounded.Person to Color(0xff2f86de)
        Seen.FACE -> Icons.Rounded.Face to Color(0xff2f86de)
        Seen.ANIMAL -> Icons.Rounded.Pets to Color(0xffd9822b)
        Seen.VEHICLE -> Icons.Rounded.DirectionsCar to Color(0xff8f63e0)
        Seen.VISITOR -> Icons.Rounded.Notifications to Color(0xffc94f7c)
        Seen.PACKAGE -> Icons.Rounded.Inventory2 to Color(0xffa9743a)
        Seen.CRY -> Icons.Rounded.ChildCare to Color(0xffc94f7c)
        Seen.OTHER -> Icons.Rounded.ErrorOutline to weak
        null -> Icons.Rounded.Movie to weak
        else -> Icons.AutoMirrored.Rounded.DirectionsRun to weak
    }
    Icon(drawing, null, Modifier.size(size), tint = color)
}

/** The days with something, and what there is of each. */
@Composable
fun RecordingsScreen(camera: String) = Page(stringResource(R.string.recordings) + " · " + Home.info.name(camera), scroll = false) {
    var day by rememberSaveable { mutableStateOf(LocalDate.now().toString()) }
    var only by rememberSaveable { mutableStateOf<String?>(null) }
    val date = LocalDate.parse(day)
    val month = YearMonth.from(date)
    val days by produceState<List<Int>?>(null, month) {
        value = null
        val answer = Home.ask(request("days", camera, month.year, month.monthValue))
        value = (answer.value as? JSONArray)?.takeIf { answer.kind == "days" }?.let { a -> (0 until a.length()).map { a.getInt(it) } }
            ?: emptyList()
    }
    val found by produceState<Day?>(null, day) {
        value = null
        val answer = Home.ask(request("recordings", camera, JSONArray(listOf(date.year, date.monthValue, date.dayOfMonth)), "main"))
        val all = answer.value as? JSONObject
        value = if (answer.kind != "recordings" || all == null) {
            Day(emptyList(), emptyList(), answer.problem)
        } else {
            fun pieces(name: String) = all.getJSONArray(name).let { a -> (0 until a.length()).map { a.getJSONArray(it) } }.map {
                Piece(it.getString(0), it.getString(1), if (it.length() > 2) it.getJSONArray(2).strings() else emptyList())
            }.reversed()
            Day(pieces("events"), pieces("files"))
        }
    }
    Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween, Alignment.CenterVertically) {
        val locale = LocalConfiguration.current.locales[0]
        IconButton({ day = month.minusMonths(1).atEndOfMonth().toString() }) { Icon(Icons.Rounded.ChevronLeft, stringResource(R.string.previous)) }
        Text(
            month.month.getDisplayName(TextStyle.FULL_STANDALONE, locale)
                .replaceFirstChar { it.titlecase(locale) } + " " + month.year,
            style = MaterialTheme.typography.titleMedium,
        )
        IconButton({ day = month.plusMonths(1).atDay(1).toString() }, enabled = month < YearMonth.now()) {
            Icon(Icons.Rounded.ChevronRight, stringResource(R.string.next))
        }
    }
    val scroll = rememberLazyListState(maxOf(0, date.dayOfMonth - 3))
    LazyRow(state = scroll, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        items((1..month.lengthOfMonth()).toList()) { d ->
            FilterChip(
                d == date.dayOfMonth, { day = month.atDay(d).toString() }, { Text("$d", Modifier.padding(6.dp)) },
                enabled = days == null || d in days.orEmpty() || d == date.dayOfMonth,
            )
        }
    }
    Text(date.format(DateTimeFormatter.ofLocalizedDate(FormatStyle.FULL)), style = MaterialTheme.typography.titleMedium)
    val now = found
    val events = now?.events.orEmpty()
    // Some cameras do not say what they saw.
    val chosen = only.takeIf { events.isNotEmpty() }
    if (events.isNotEmpty()) {
        val kinds = (Seen.MAIN + events.flatMap { it.seen } + listOfNotNull(chosen)).distinct()
        // All in sight, in as many lines as they need.
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            (listOf(null) + kinds).forEach { k ->
                val many = if (k == null) events.size else events.count { k in it.seen }
                FilterChip(
                    k == chosen, { only = k },
                    { Text(stringResource(if (k == null) R.string.all else Names.kind(k)) + "  $many") },
                    leadingIcon = k?.let { { Drawing(it, 18.dp) } },
                )
            }
        }
    }
    val wanted = { p: Piece -> chosen == null || chosen in p.seen }
    LazyColumn(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (now == null) item { Box(Modifier.fillMaxWidth().padding(32.dp), Alignment.Center) { CircularProgressIndicator() } }
        if (now?.problem != null) item { Problem(stringResource(Names.problem(now.problem))) }
        if (now != null && now.problem == null && now.files.isEmpty() && now.events.isEmpty()) {
            item { Text(stringResource(R.string.nothing_recorded), Modifier.padding(24.dp)) }
        }
        if (chosen != null && events.none(wanted)) {
            item { Text(stringResource(R.string.nothing_like_it), Modifier.padding(24.dp)) }
        }
        items(events.filter(wanted)) { PieceRow(camera, it, whole = false) }
        val files = now?.files.orEmpty().filter(wanted)
        if (files.isNotEmpty()) {
            item { Text(stringResource(R.string.whole_files), Modifier.padding(top = 12.dp), style = MaterialTheme.typography.titleMedium) }
        }
        items(files) { PieceRow(camera, it, whole = true) }
    }
}

@Composable
private fun PieceRow(camera: String, piece: Piece, whole: Boolean) {
    val lasts = Duration.between(LocalDateTime.parse(piece.start), LocalDateTime.parse(piece.end)).seconds
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(MaterialTheme.colorScheme.surfaceContainer)
            .clickable { Navigation.go(Place.Recorded(camera, piece.start, piece.end)) }.padding(14.dp),
        Arrangement.spacedBy(14.dp), Alignment.CenterVertically,
    ) {
        Drawing(if (whole) null else piece.seen.firstOrNull() ?: Seen.MOTION)
        val names = piece.seen.ifEmpty { listOf(Seen.MOTION) }.map { stringResource(Names.seen(it)) }.joinToString()
        Text(
            if (whole) time(piece.start) + " – " + time(piece.end) else time(piece.start) + "  " + names,
            Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge,
        )
        if (whole && piece.seen.isNotEmpty()) {
            Row(Modifier.semantics { contentDescription = names }, Arrangement.spacedBy(2.dp)) { piece.seen.forEach { Drawing(it, 18.dp) } }
        }
        Text("%d:%02d".format(lasts / 60, lasts % 60), color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** Plays a recording. Moving to another point opens it again from there. */
@Composable
fun RecordedScreen(camera: String, start: String, end: String) {
    val context = LocalContext.current
    val first = remember(start) { LocalDateTime.parse(start) }
    val length = remember(start, end) { Duration.between(first, LocalDateTime.parse(end)).toMillis().coerceAtLeast(1000) }
    var from by rememberSaveable { mutableLongStateOf(0) }
    var again by remember { mutableIntStateOf(0) }
    // The light one comes sooner from outside, and to old phones.
    var best by rememberSaveable { mutableStateOf(false) }
    var paused by rememberSaveable { mutableStateOf(false) }
    var sound by rememberSaveable { mutableStateOf(true) }
    var speed by rememberSaveable { mutableIntStateOf(100) }
    var state by remember { mutableStateOf(Playing()) }
    var view by remember { mutableStateOf<View?>(null) }
    var dragging by remember { mutableStateOf<Float?>(null) }
    var saving by remember { mutableStateOf(false) }
    val wide = fullScreen()
    LaunchedEffect(view, paused, speed) {
        view?.pause(paused)
        view?.speed(speed)
    }
    val at = (from + state.at).coerceAtMost(length)
    val video = @Composable { modifier: Modifier ->
        key(from, again) {
            Video(camera, first.plusSeconds(from / 1000).format(MOMENT) + "/" + end, best, sound && speed == 100, modifier, onView = { view = it }, onTap = { paused = !paused }) { state = it }
        }
    }
    if (wide) return video(Modifier.fillMaxSize())
    Page(Home.info.name(camera)) {
        video(Modifier.fillMaxWidth().aspectRatio(16 / 9f).clip(RoundedCornerShape(14.dp)))
        val shown = dragging?.toLong() ?: at
        Text(
            listOf(first.plusNanos(shown * 1_000_000).format(TIME), realQuality(state)).filter { it.isNotBlank() }.joinToString("  ·  "),
            Modifier.fillMaxWidth(), textAlign = TextAlign.Center,
        )
        Slider(
            dragging ?: at.toFloat(), { dragging = it }, valueRange = 0f..length.toFloat(),
            onValueChangeFinished = {
                dragging?.let {
                    from = it.toLong() / 1000 * 1000
                    state = Playing()
                    again++
                }
                dragging = null
                paused = false
            },
        )
        Row(Modifier.fillMaxWidth(), Arrangement.SpaceEvenly, Alignment.CenterVertically) {
            IconButton({ sound = !sound }) {
                Icon(if (sound) Icons.AutoMirrored.Rounded.VolumeUp else Icons.AutoMirrored.Rounded.VolumeOff, stringResource(R.string.sound))
            }
            FilledTonalIconButton(
                {
                    if (state.over) {
                        from = 0
                        state = Playing()
                        again++
                        paused = false
                    } else {
                        paused = !paused
                    }
                },
                Modifier.size(72.dp),
            ) {
                val stopped = paused || state.over
                Icon(
                    if (stopped) Icons.Rounded.PlayArrow else Icons.Rounded.Pause,
                    stringResource(if (stopped) R.string.play else R.string.pause), Modifier.size(40.dp),
                )
            }
            IconButton(
                {
                    saving = true
                    Home.scope.launch {
                        val good = withContext(Dispatchers.IO) {
                            val clip = Gallery.Video(context, camera)
                            clip.end(Native.clip(camera, "$start/$end", true, clip.descriptor()) == null)
                        }
                        saving = false
                        context.say(if (good) R.string.saved else R.string.not_saved)
                    }
                },
                enabled = !saving,
            ) {
                if (saving) CircularProgressIndicator(Modifier.size(24.dp)) else Icon(Icons.Rounded.Download, stringResource(R.string.save))
            }
        }
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally)) {
            listOf(false to R.string.fluent, true to R.string.best).forEach { (which, name) ->
                FilterChip(best == which, {
                    if (best != which) {
                        from = at / 1000 * 1000
                        state = Playing()
                        best = which
                        again++
                    }
                }, { Text(stringResource(name)) })
            }
        }
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally)) {
            listOf(50, 100, 200, 400, 800).forEach { s ->
                FilterChip(speed == s, { speed = s }, { Text(if (s < 100) "½×" else "${s / 100}×") })
            }
        }
        Text(stringResource(R.string.quality_detail), Modifier.fillMaxWidth(), style = MaterialTheme.typography.bodySmall, textAlign = TextAlign.Center)
    }
}
