package io.github.pablosoage.camgrove.ui

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.WindowManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.VolumeOff
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.CameraAlt
import androidx.compose.material.icons.rounded.Campaign
import androidx.compose.material.icons.rounded.FiberManualRecord
import androidx.compose.material.icons.rounded.Forum
import androidx.compose.material.icons.rounded.Headphones
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.KeyboardArrowUp
import androidx.compose.material.icons.rounded.Lightbulb
import androidx.compose.material.icons.rounded.Mic
import androidx.compose.material.icons.rounded.OpenWith
import androidx.compose.material.icons.rounded.Remove
import androidx.compose.material.icons.rounded.SdCard
import androidx.compose.material.icons.rounded.CenterFocusStrong
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material.icons.rounded.StopCircle
import androidx.compose.material.icons.rounded.VideoLibrary
import androidx.compose.material3.AssistChip
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import io.github.pablosoage.camgrove.Actions
import io.github.pablosoage.camgrove.Gallery
import io.github.pablosoage.camgrove.Home
import io.github.pablosoage.camgrove.Listening
import io.github.pablosoage.camgrove.Names
import io.github.pablosoage.camgrove.Playing
import io.github.pablosoage.camgrove.R
import io.github.pablosoage.camgrove.Talk
import io.github.pablosoage.camgrove.Target
import io.github.pablosoage.camgrove.View
import io.github.pablosoage.camgrove.objects
import io.github.pablosoage.camgrove.request
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

/** The video of a camera, with the last photo until it comes. Two fingers bring it closer. */
@Composable
fun Video(
    camera: String,
    times: String?,
    main: Boolean,
    sound: Boolean,
    modifier: Modifier = Modifier,
    closer: Boolean = true,
    second: Boolean = false,
    onView: (View?) -> Unit = {},
    onTap: () -> Unit = {},
    onState: (Playing) -> Unit = {},
) {
    var view by remember { mutableStateOf<View?>(null) }
    var state by remember { mutableStateOf(Playing()) }
    var scale by remember { mutableFloatStateOf(1f) }
    var offset by remember { mutableStateOf(Offset.Zero) }
    val report by rememberUpdatedState(onState)
    val give by rememberUpdatedState(onView)
    val hear by rememberUpdatedState(sound)
    val tap by rememberUpdatedState(onTap)
    LaunchedEffect(view) {
        val now = view ?: return@LaunchedEffect
        while (true) {
            withContext(Dispatchers.Default) { now.state() }?.let {
                state = it
                report(it)
            }
            delay(if (state.playing) 500 else 100)
        }
    }
    LaunchedEffect(view, sound) { view?.sound(sound) }
    val ratio = if (state.width > 0) state.width.toFloat() / state.height else 16 / 9f
    Box(
        modifier.clipToBounds().background(Color.Black)
            .pointerInput(closer) {
                detectTapGestures(onDoubleTap = if (closer) ({ scale = 1f; offset = Offset.Zero }) else null) { tap() }
            }
            .pointerInput(closer) {
                if (!closer) return@pointerInput
                detectTransformGestures { _, pan, zoom, _ ->
                    scale = (scale * zoom).coerceIn(1f, 8f)
                    val (x, y) = size.width * (scale - 1) / 2 to size.height * (scale - 1) / 2
                    offset = Offset((offset.x + pan.x).coerceIn(-x, x), (offset.y + pan.y).coerceIn(-y, y))
                }
            },
        Alignment.Center,
    ) {
        // Another quality, or lens, is another decoder: it needs a new surface.
        key(main, second) {
            AndroidView(
                factory = { context ->
                    SurfaceView(context).apply {
                        holder.addCallback(object : SurfaceHolder.Callback {
                            override fun surfaceCreated(holder: SurfaceHolder) {
                                view = View(camera, times, main, holder.surface, hear, second).also { give(it) }
                            }

                            override fun surfaceChanged(holder: SurfaceHolder, format: Int, w: Int, h: Int) = Unit

                            override fun surfaceDestroyed(holder: SurfaceHolder) {
                                give(null)
                                view?.close()
                                view = null
                            }
                        })
                    }
                },
                update = {
                    it.scaleX = scale
                    it.scaleY = scale
                    it.translationX = offset.x
                    it.translationY = offset.y
                },
                modifier = Modifier.aspectRatio(ratio),
            )
        }
        if (!state.playing && !state.over) {
            if (times == null) Home.photos[camera]?.let { Image(it, null, Modifier.aspectRatio(ratio), alpha = 0.6f) }
            CircularProgressIndicator(color = Color.White)
        }
        val problem = when {
            state.undecodable -> stringResource(R.string.undecodable)
            state.problem != null -> stringResource(Names.problem(state.problem!!))
            else -> null
        }
        if (problem != null) {
            Text(
                problem, Modifier.align(Alignment.BottomCenter).background(Color(0xaa000000)).padding(12.dp).fillMaxWidth(),
                color = Color.White, textAlign = TextAlign.Center,
            )
        }
    }
}

/** What it really is, measured in what arrives. */
@Composable
fun realQuality(p: Playing): String = if (!p.playing) "" else "%d×%d  %s  %.0f fps  %.1f Mbit/s".format(
    p.width, p.height, when (p.codec) { "h265" -> "H.265"; "h264" -> "H.264"; else -> "" }, p.fps, p.kbps / 1000.0,
)

/** With the phone on its side there is only video, and the screen does not turn off. */
@Composable
fun fullScreen(): Boolean {
    val context = LocalContext.current
    val wide = LocalConfiguration.current.orientation == Configuration.ORIENTATION_LANDSCAPE
    DisposableEffect(wide) {
        val window = (context as Activity).window
        val bars = WindowCompat.getInsetsController(window, window.decorView)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        if (wide) {
            bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            bars.hide(WindowInsetsCompat.Type.systemBars())
        }
        onDispose {
            bars.show(WindowInsetsCompat.Type.systemBars())
            window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        }
    }
    return wide
}

/** Many cameras at once. Only those on the screen send video, and the small one. */
@Composable
fun WallScreen(target: Target) {
    val info = Home.info
    val wide = fullScreen()
    val cameras = info.of(target).filter { it.online }
    val grid = @Composable { modifier: Modifier ->
        BoxWithConstraints(modifier.fillMaxSize(), Alignment.Center) {
            // As big as they can be with all of them on the screen, and not smaller than what can be seen.
            fun size(columns: Int): Dp {
                val rows = (cameras.size + columns - 1) / columns
                return minOf(maxWidth / columns, maxHeight / maxOf(rows, 1) * 16 / 9)
            }
            val columns = (1..4).maxBy { size(it) }
            val width = maxOf(size(columns), minOf(maxWidth, 160.dp))
            val fit = minOf(columns, (maxWidth / width).toInt().coerceAtLeast(1))
            LazyVerticalGrid(
                GridCells.Fixed(fit), Modifier.width(width * fit),
                verticalArrangement = Arrangement.spacedBy(2.dp), horizontalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                items(cameras, key = { it.id }) { camera ->
                    Box {
                        Video(
                            camera.id, null, main = false, sound = false, Modifier.fillMaxWidth().aspectRatio(16 / 9f), closer = false,
                            onTap = { Navigation.go(Place.Live(camera.id)) },
                        )
                        Text(
                            camera.name, Modifier.align(Alignment.TopStart).background(Color(0x99000000)).padding(8.dp, 2.dp),
                            color = Color.White, maxLines = 1, style = MaterialTheme.typography.labelMedium,
                        )
                    }
                }
            }
        }
    }
    if (wide) grid(Modifier.background(Color.Black)) else Page(info.targets.firstOrNull { it.first == target }?.second ?: stringResource(R.string.all_cameras), scroll = false) { grid(Modifier) }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun LiveScreen(camera: String) {
    val context = LocalContext.current
    var best by rememberSaveable { mutableStateOf(false) }
    var sound by rememberSaveable { mutableStateOf(false) }
    var state by remember { mutableStateOf(Playing()) }
    var view by remember { mutableStateOf<View?>(null) }
    var moving by rememberSaveable { mutableStateOf(false) }
    var light by remember { mutableStateOf(false) }
    var saving by remember { mutableStateOf<Gallery.Video?>(null) }
    var second by rememberSaveable { mutableStateOf(false) }
    val lenses by produceState(false, camera) {
        val answer = Home.ask(request("second_lens", camera))
        value = answer.kind == "second_lens" && answer.value == true
    }
    // The camera stops by itself after a minute.
    var there by remember { mutableStateOf(false) }
    LaunchedEffect(there) { if (there) { delay(60_000); there = false } }
    val wide = fullScreen()
    val saved = stringResource(R.string.saved)
    val notSaved = stringResource(R.string.not_saved)

    fun endSaving() {
        val video = saving ?: return
        saving = null
        val from = view
        Home.scope.launch {
            val good = withContext(Dispatchers.IO) { video.end(from?.save(-1) ?: true) }
            context.say(if (good) saved else notSaved)
        }
    }
    DisposableEffect(camera) { onDispose { endSaving() } }

    val video = @Composable { modifier: Modifier ->
        Video(camera, null, best, sound, modifier, second = second, onView = { if (it == null) endSaving(); view = it }) { state = it }
    }
    if (wide) return Box(Modifier.fillMaxSize().background(Color.Black)) {
        video(Modifier.fillMaxSize())
        Text(
            realQuality(state), color = Color.White, style = MaterialTheme.typography.labelMedium,
            modifier = Modifier.align(Alignment.TopEnd).padding(12.dp).clip(RoundedCornerShape(6.dp))
                .background(Color(0x88000000)).padding(horizontal = 8.dp, vertical = 3.dp),
        )
    }
    Page(Home.info.name(camera), scroll = false) {
        val ratio = if (state.width > 0) state.width.toFloat() / state.height else 16 / 9f
        video(Modifier.fillMaxWidth().aspectRatio(ratio.coerceAtLeast(1f)).clip(RoundedCornerShape(14.dp)))
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            FilterChip(!best, { best = false }, { Text(stringResource(R.string.fluent)) })
            FilterChip(best, { best = true }, { Text(stringResource(R.string.best)) })
            if (lenses) FilterChip(second, { second = !second }, { Text(stringResource(R.string.other_lens)) })
            Text(
                realQuality(state), Modifier.weight(1f), textAlign = TextAlign.End,
                style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()), Arrangement.spacedBy(14.dp)) {
            FlowRow(
                Modifier.fillMaxWidth(), Arrangement.SpaceEvenly, Arrangement.spacedBy(14.dp), maxItemsInEachRow = 4,
            ) {
                val sirens = Home.sirenSince
                val sounding = sirens != null && System.currentTimeMillis() - sirens < 180_000
                BigButton(if (sound) Icons.AutoMirrored.Rounded.VolumeUp else Icons.AutoMirrored.Rounded.VolumeOff, R.string.sound, on = sound) {
                    sound = !sound
                }
                TalkButton(camera) { talking -> if (talking) sound = true }
                BigButton(Icons.Rounded.CameraAlt, R.string.photo) {
                    Home.scope.launch {
                        val photo = Home.photo(camera, main = true, second)
                        val good = photo != null && withContext(Dispatchers.IO) { Gallery.photo(context, camera, photo) }
                        context.say(if (good) saved else notSaved)
                    }
                }
                BigButton(Icons.Rounded.FiberManualRecord, R.string.record_here, on = saving != null) {
                    if (saving != null) {
                        endSaving()
                    } else {
                        Home.scope.launch {
                            val video = withContext(Dispatchers.IO) {
                                Gallery.Video(context, camera).takeIf { v ->
                                    v.descriptor().let { it >= 0 && view?.save(it) == true }.also { if (!it) v.end(false) }
                                }
                            }
                            saving = video
                            if (video == null) context.say(notSaved)
                        }
                    }
                }
                BigButton(Icons.Rounded.SdCard, R.string.record_there, on = there) {
                    val on = !there
                    Home.scope.launch {
                        val problem = Home.ask(request("record_now", camera, if (on) 60 else 0)).problem
                        if (problem == null) there = on
                        context.say(problem?.let { Names.problem(it) } ?: if (on) R.string.record_there_detail else R.string.done)
                    }
                }
                BigButton(if (sounding) Icons.Rounded.StopCircle else Icons.Rounded.Campaign, R.string.siren, on = sounding, color = Alarm) {
                    Home.scope.launch {
                        context.sayProblems(Home.act(Actions.SIREN, !sounding, Target.These(listOf(camera))))
                    }
                }
                BigButton(Icons.Rounded.Lightbulb, R.string.light, on = light) {
                    light = !light
                    Home.scope.launch {
                        context.sayProblems(Home.act(Actions.SPOTLIGHT, light, Target.These(listOf(camera))))
                    }
                }
                BigButton(Icons.Rounded.OpenWith, R.string.move, on = moving) { moving = !moving }
                BigButton(Icons.Rounded.Headphones, R.string.listen_only, on = Listening.camera == camera) {
                    if (Listening.camera == camera) {
                        Listening.stop()
                    } else {
                        sound = false
                        Listening.start(context, camera)
                        context.say(R.string.listening_detail)
                    }
                }
            }
            if (moving) Movement(camera)
            Replies(camera)
            Section {
                Line(stringResource(R.string.recordings), icon = Icons.Rounded.VideoLibrary, onClick = {
                    Navigation.go(Place.Recordings(camera))
                })
                Line(stringResource(R.string.section_detection), icon = Icons.Rounded.CenterFocusStrong, onClick = {
                    Navigation.go(Place.Detection(camera))
                })
                Line(stringResource(R.string.settings), icon = Icons.Rounded.Settings, onClick = {
                    Navigation.go(Place.CameraSettings(camera))
                })
            }
        }
    }
}

@Composable
private fun BigButton(
    icon: ImageVector,
    text: Int,
    modifier: Modifier = Modifier,
    on: Boolean = false,
    color: Color = MaterialTheme.colorScheme.primary,
    onClick: (() -> Unit)?,
) = Column(Modifier.widthIn(min = 76.dp, max = 92.dp), horizontalAlignment = Alignment.CenterHorizontally) {
    val back = if (on) color else MaterialTheme.colorScheme.surfaceContainerHighest
    val front = when {
        !on -> MaterialTheme.colorScheme.onSurface
        color == MaterialTheme.colorScheme.primary -> MaterialTheme.colorScheme.onPrimary
        else -> Color.White
    }
    val content = @Composable {
        Box(Modifier.size(56.dp), Alignment.Center) { Icon(icon, stringResource(text), Modifier.size(24.dp), tint = front) }
    }
    if (onClick != null) Surface(onClick, modifier, shape = RoundedCornerShape(18.dp), color = back, content = content)
    else Surface(modifier, shape = RoundedCornerShape(18.dp), color = back, content = content)
    Text(
        stringResource(text), Modifier.padding(top = 6.dp), textAlign = TextAlign.Center,
        style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

@SuppressLint("MissingPermission")
@Composable
private fun TalkButton(camera: String, onTalk: (Boolean) -> Unit) {
    val context = LocalContext.current
    var talk by remember { mutableStateOf<Talk?>(null) }
    fun begin() {
        onTalk(true)
        talk = Talk(camera) { good ->
            Home.scope.launch {
                talk = null
                if (!good) context.say(R.string.cannot_talk)
            }
        }
    }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { if (it) begin() }
    DisposableEffect(camera) { onDispose { talk?.end() } }
    BigButton(Icons.Rounded.Mic, if (talk == null) R.string.talk else R.string.talking, on = talk != null) {
        when {
            talk != null -> talk?.end()
            context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED -> begin()
            else -> ask.launch(Manifest.permission.RECORD_AUDIO)
        }
    }
}

/** The arrows move while they are pressed. */
@Composable
private fun Movement(camera: String) {
    val context = LocalContext.current
    val presets by produceState(emptyList<Pair<Int, String>>(), camera) {
        val answer = Home.ask(request("presets", camera))
        if (answer.kind == "presets") value = (answer.value as JSONArray).objects().map { it.getInt("id") to it.getString("name") }
    }
    val zoom by produceState<IntArray?>(null, camera) {
        val answer = Home.ask(request("zoom", camera))
        if (answer.kind == "zoom") value = (answer.value as JSONArray).let { a -> IntArray(3) { a.getInt(it) } }
    }
    fun turn(to: String) = Home.scope.launch {
        Home.ask(request("turn", camera, to, 32)).problem?.let { if (to != "stop") context.say(Names.problem(it)) }
    }
    val arrow = @Composable { icon: ImageVector, to: String, name: Int ->
        Surface(
            Modifier.size(64.dp).pointerInput(to) {
                awaitEachGesture {
                    awaitFirstDown()
                    turn(to)
                    waitForUpOrCancellation()
                    turn("stop")
                }
            },
            shape = CircleShape, color = MaterialTheme.colorScheme.primaryContainer,
        ) { Box(contentAlignment = Alignment.Center) { Icon(icon, stringResource(name), Modifier.size(36.dp)) } }
    }
    Section(stringResource(R.string.move)) {
        Row(Modifier.fillMaxWidth().padding(8.dp), Arrangement.SpaceEvenly, Alignment.CenterVertically) {
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                arrow(Icons.Rounded.KeyboardArrowUp, "up", R.string.turn_up)
                Row(horizontalArrangement = Arrangement.spacedBy(56.dp)) {
                    arrow(Icons.AutoMirrored.Rounded.KeyboardArrowLeft, "left", R.string.turn_left)
                    arrow(Icons.AutoMirrored.Rounded.KeyboardArrowRight, "right", R.string.turn_right)
                }
                arrow(Icons.Rounded.KeyboardArrowDown, "down", R.string.turn_down)
            }
            Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
                arrow(Icons.Rounded.Add, "zoom_in", R.string.turn_zoom_in)
                arrow(Icons.Rounded.Remove, "zoom_out", R.string.turn_zoom_out)
            }
        }
        zoom?.let { (now, from, to) ->
            var at by remember(now) { mutableFloatStateOf(now.toFloat()) }
            Slider(
                at, { at = it }, Modifier.padding(horizontal = 16.dp), valueRange = from.toFloat()..to.toFloat(),
                onValueChangeFinished = { Home.scope.launch { Home.ask(request("set_zoom", camera, at.toInt())) } },
            )
        }
        if (presets.isNotEmpty()) {
            Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp), Arrangement.spacedBy(8.dp)) {
                presets.forEach { (id, name) ->
                    AssistChip({ Home.scope.launch { Home.ask(request("go_to", camera, id)) } }, { Text(name) })
                }
            }
        }
        Patrols(camera)
        var naming by remember { mutableStateOf(false) }
        Line(stringResource(R.string.save_place), icon = Icons.Rounded.Add, onClick = { naming = true })
        if (naming) {
            AskText(stringResource(R.string.save_place), close = { naming = false }) { name ->
                val free = (1..64).first { id -> presets.none { it.first == id } }
                Home.tell(request("save_preset", camera, JSONObject().put("id", free).put("name", name)))
            }
        }
    }
}

/** The rounds that it goes through by itself. */
@Composable
private fun Patrols(camera: String) {
    val context = LocalContext.current
    var look by remember { mutableIntStateOf(0) }
    val rounds by produceState(emptyList<JSONObject>(), camera, look) {
        val answer = Home.ask(request("patrols", camera))
        if (answer.kind == "patrols") value = (answer.value as JSONArray).objects()
    }
    if (rounds.isEmpty()) return
    Text(stringResource(R.string.patrols), Modifier.padding(horizontal = 16.dp), style = MaterialTheme.typography.labelLarge)
    Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp), Arrangement.spacedBy(8.dp)) {
        rounds.forEach { r ->
            val going = r.getBoolean("going")
            FilterChip(going, {
                Home.scope.launch {
                    Home.ask(request("patrol", camera, r.getInt("id"), !going)).problem?.let { context.say(Names.problem(it)) }
                    look++
                }
            }, { Text(r.getString("name")) })
        }
    }
}

/** What the camera can say by itself: "leave it at the door". */
@Composable
private fun Replies(camera: String) {
    val replies by produceState(emptyList<Pair<Int, String>>(), camera) {
        val answer = Home.ask(request("replies", camera))
        if (answer.kind == "replies") {
            val all = answer.value as JSONArray
            value = (0 until all.length()).map { all.getJSONArray(it) }.map { it.getInt(0) to it.getString(1) }
        }
    }
    if (replies.isEmpty()) return
    Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
        replies.forEach { (id, name) ->
            AssistChip(
                { Home.scope.launch { Home.ask(request("reply", camera, id)) } }, { Text(name) },
                leadingIcon = { Icon(Icons.Rounded.Forum, null) },
            )
        }
    }
}
