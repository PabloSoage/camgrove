package io.github.pablosoage.camgrove.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.FilterChip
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
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import io.github.pablosoage.camgrove.Area
import io.github.pablosoage.camgrove.Hidden
import io.github.pablosoage.camgrove.Home
import io.github.pablosoage.camgrove.Names
import io.github.pablosoage.camgrove.R
import io.github.pablosoage.camgrove.request
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.json.JSONObject

/** The parts of the picture that a camera covers, drawn over it. Nothing if it does not cover any. */
@Composable
fun HiddenAreas(camera: String) {
    val context = LocalContext.current
    var look by remember { mutableIntStateOf(0) }
    var first by remember { mutableStateOf<Hidden?>(null) }
    var now by remember { mutableStateOf<Hidden?>(null) }
    // One after another: the last one is the one that stays.
    val turn = remember { Mutex() }
    val photo by produceState<ImageBitmap?>(Home.photos[camera], camera) {
        Home.photo(camera, main = false)?.let { Home.decode(it, 1280) }?.let { value = it.asImageBitmap() }
    }
    LaunchedEffect(look) {
        val answer = Home.ask(request("hidden", camera))
        val found = (answer.value as? JSONObject)?.takeIf { answer.kind == "hidden" }?.let(Hidden::parse)
        if (first == null) first = found
        now = found
    }
    val hidden = now ?: return
    fun change(to: Hidden) {
        now = to
        Home.scope.launch {
            turn.withLock { Home.ask(request("set_hidden", camera, to.json())).problem }?.let {
                context.say(Names.problem(it))
                look++
            }
        }
    }
    Section(stringResource(R.string.hidden_areas)) {
        val small = MaterialTheme.typography.bodySmall
        Text(stringResource(R.string.hidden_areas_touch), Modifier.padding(horizontal = 16.dp), style = small)
        SwitchLine(stringResource(R.string.set_privacy_mask), hidden.on) { change(hidden.copy(on = it)) }
        if (hidden.most == 0) {
            Text(stringResource(R.string.hidden_areas_turn), Modifier.padding(horizontal = 16.dp), style = small)
            return@Section
        }
        // Only when it is asked for: whoever goes down the page with a finger over the picture would cover it.
        var drawing by remember { mutableStateOf(false) }
        Picture(photo, hidden, drawing) { change(it) }
        FlowRow(Modifier.padding(horizontal = 16.dp), Arrangement.spacedBy(8.dp)) {
            FilterChip(drawing, { drawing = !drawing }, { Text(stringResource(R.string.cover)) }, enabled = drawing || hidden.areas.size < hidden.most)
            TextButton({ change(hidden.copy(areas = emptyList())) }, enabled = hidden.areas.isNotEmpty()) {
                Text(stringResource(R.string.remove_all))
            }
            first?.takeIf { it != hidden }?.let { TextButton({ change(it) }) { Text(stringResource(R.string.as_it_was)) } }
        }
        Text(
            stringResource(R.string.hidden_areas_count, "${hidden.areas.size}", "${hidden.most}"),
            Modifier.padding(horizontal = 16.dp), style = small,
        )
    }
}

@Composable
private fun Picture(photo: ImageBitmap?, hidden: Hidden, drawing: Boolean, change: (Hidden) -> Unit) {
    var new by remember { mutableStateOf<Area?>(null) }
    val accent = MaterialTheme.colorScheme.primary
    val ratio = photo?.let { it.width.toFloat() / it.height } ?: (16f / 9f)
    val name = stringResource(R.string.hidden_areas)
    Box(Modifier.fillMaxWidth().padding(vertical = 8.dp).aspectRatio(ratio).clipToBounds()) {
        photo?.let { Image(it, null, Modifier.matchParentSize(), contentScale = ContentScale.FillBounds) }
        Canvas(
            Modifier.matchParentSize().testTag("hidden").semantics { contentDescription = name }.pointerInput(hidden, drawing) {
                val whole = Size(size.width.toFloat(), size.height.toFloat())
                awaitEachGesture {
                    val down = awaitFirstDown()
                    if (drawing) down.consume()
                    var last = down.position
                    var moved = false
                    while (true) {
                        val next = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                        // Then it is to move the page.
                        if (next.isConsumed) moved = true
                        last = next.position
                        if ((last - down.position).getDistance() > viewConfiguration.touchSlop) moved = true
                        if (drawing) {
                            next.consume()
                            new = Area.between(down.position.x / whole.width, down.position.y / whole.height, last.x / whole.width, last.y / whole.height)
                        }
                        if (!next.pressed) break
                    }
                    val drawn = new
                    new = null
                    if (!moved) {
                        // The last one is above the others.
                        val i = hidden.areas.indexOfLast { it.on(whole).contains(last) }
                        if (i >= 0) change(hidden.copy(areas = hidden.areas.filterIndexed { n, _ -> n != i }))
                    } else if (drawn != null && drawn.isSeen && hidden.areas.size < hidden.most) {
                        change(hidden.copy(on = true, areas = hidden.areas + drawn))
                    }
                }
            },
        ) {
            hidden.areas.forEach {
                val at = it.on(size)
                drawRect(Color.Black.copy(alpha = if (hidden.on) 0.85f else 0.45f), at.topLeft, at.size)
                drawRect(Color.White.copy(alpha = 0.7f), at.topLeft, at.size, style = Stroke(1.5.dp.toPx()))
            }
            new?.on(size)?.let {
                drawRect(accent.copy(alpha = 0.3f), it.topLeft, it.size)
                drawRect(accent, it.topLeft, it.size, style = Stroke(2.dp.toPx()))
            }
        }
    }
}

private fun Area.on(whole: Size) = Rect(
    Offset(x * whole.width / 1000, y * whole.height / 1000), Size(width * whole.width / 1000, height * whole.height / 1000),
)
