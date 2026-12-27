package io.github.pablosoage.camgrove.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Campaign
import androidx.compose.material.icons.rounded.Email
import androidx.compose.material.icons.rounded.FiberManualRecord
import androidx.compose.material.icons.rounded.GridView
import androidx.compose.material.icons.rounded.NotificationsActive
import androidx.compose.material.icons.rounded.StopCircle
import androidx.compose.material.icons.rounded.Videocam
import androidx.compose.material.icons.rounded.VideocamOff
import androidx.compose.material.icons.rounded.Warning
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import io.github.pablosoage.camgrove.Actions
import io.github.pablosoage.camgrove.Camera
import io.github.pablosoage.camgrove.Home
import io.github.pablosoage.camgrove.Names
import io.github.pablosoage.camgrove.R
import io.github.pablosoage.camgrove.Target
import io.github.pablosoage.camgrove.request
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONArray

private val ICONS = mapOf(
    Actions.EMAIL to Icons.Rounded.Email,
    Actions.SIREN_ON_ALARM to Icons.Rounded.NotificationsActive,
    Actions.RECORDING to Icons.Rounded.FiberManualRecord,
)

/** Everything that is used every day, without going into any menu. */
@Composable
fun HomeTab() {
    val info = Home.info
    var group by rememberSaveable { mutableStateOf<String?>(null) }
    val target = group?.takeIf { it in info.groups }?.let { Target.Group(it) } ?: Target.All
    val cameras = info.cameras.filter { target !is Target.Group || it.id in info.groups.getValue(target.name) }
    var asking by remember { mutableStateOf<String?>(null) }

    val owner = LocalLifecycleOwner.current
    LaunchedEffect(owner, info.cameras) {
        // Only while it is seen.
        owner.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            while (true) {
                Home.refreshPhotos()
                delay(15_000)
            }
        }
    }
    if (Home.known && info.cameras.isEmpty()) return Welcome()

    LazyVerticalGrid(
        GridCells.Adaptive(280.dp),
        contentPadding = PaddingValues(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        modifier = Modifier.fillMaxSize(),
    ) {
        val whole: (String, @Composable () -> Unit) -> Unit = { key, content ->
            item(key, span = { GridItemSpan(maxLineSpan) }) { content() }
        }
        Home.hubProblem?.let { problem ->
            whole("problem") { Problem(stringResource(R.string.hub) + ": " + stringResource(Names.problem(problem))) }
        }
        whole("siren") { SirenButton(target) { asking = Actions.SIREN } }
        if (info.modes.isNotEmpty()) whole("modes") { Modes() }
        whole("switches") { Switches(target, cameras) { asking = it } }
        if (info.groups.isNotEmpty()) {
            whole("groups") {
                Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
                    FilterChip(group == null, { group = null }, { Text(stringResource(R.string.all)) })
                    info.groups.keys.forEach { g -> FilterChip(group == g, { group = g }, { Text(g) }) }
                }
            }
        }
        if (cameras.count { it.online } > 1) {
            whole("wall") {
                FilledTonalButton(
                    { Navigation.go(Place.Wall((target as? Target.Group)?.name)) }, Modifier.fillMaxWidth().heightIn(min = 52.dp),
                ) {
                    Icon(Icons.Rounded.GridView, null)
                    Spacer(Modifier.width(8.dp))
                    Text(stringResource(R.string.watch_all))
                }
            }
        }
        items(cameras, key = { it.id }) { CameraCard(it) }
    }
    asking?.let { ActionDialog(it, cameras) { asking = null } }
}

@Composable
fun Problem(text: String) = Surface(
    color = MaterialTheme.colorScheme.errorContainer, shape = RoundedCornerShape(12.dp), modifier = Modifier.fillMaxWidth(),
) {
    Row(Modifier.padding(14.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Icon(Icons.Rounded.Warning, null)
        Text(text)
    }
}

@Composable
private fun Welcome() = Column(
    Modifier.fillMaxSize().padding(32.dp).verticalScroll(rememberScrollState()),
    Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
    Alignment.CenterHorizontally,
) {
    Icon(Icons.Rounded.Videocam, null, Modifier.size(72.dp), tint = MaterialTheme.colorScheme.primary)
    Text(stringResource(R.string.welcome), style = MaterialTheme.typography.headlineSmall, textAlign = TextAlign.Center)
    Button({ Navigation.go(Place.AddCamera) }, Modifier.fillMaxWidth().heightIn(min = 56.dp)) {
        Text(stringResource(R.string.add_camera))
    }
    FilledTonalButton({ Navigation.go(Place.Hub) }, Modifier.fillMaxWidth().heightIn(min = 56.dp)) {
        Text(stringResource(R.string.use_a_hub))
    }
}

@Composable
private fun SirenButton(target: Target, ask: () -> Unit) {
    val context = LocalContext.current
    val since = Home.sirenSince
    var sounding by remember { mutableStateOf(false) }
    LaunchedEffect(since) {
        // They stop by themselves after three minutes.
        val left = (since ?: 0) + 180_000 - System.currentTimeMillis()
        sounding = left > 0
        if (sounding) {
            delay(left)
            sounding = false
        }
    }
    val stopped = stringResource(R.string.sirens_stopped)
    val colors = with(MaterialTheme.colorScheme) {
        // It is only loud while they sound.
        if (sounding) ButtonDefaults.buttonColors(Alarm, Color.White) else ButtonDefaults.buttonColors(errorContainer, onErrorContainer)
    }
    Button(
        onClick = {
            if (sounding) {
                Home.scope.launch { context.sayProblems(Home.act(Actions.SIREN, false, Target.All), stopped) }
            } else {
                ask()
            }
        },
        colors = colors,
        shape = RoundedCornerShape(16.dp),
        modifier = Modifier.fillMaxWidth().heightIn(min = 60.dp),
    ) {
        Icon(if (sounding) Icons.Rounded.StopCircle else Icons.Rounded.Campaign, null, Modifier.size(24.dp))
        Spacer(Modifier.width(12.dp))
        val of = (target as? Target.Group)?.name
        Text(
            when {
                sounding -> stringResource(R.string.stop_sirens)
                of != null -> stringResource(R.string.siren_of, of)
                else -> stringResource(R.string.siren_all)
            },
            style = MaterialTheme.typography.titleMedium,
        )
    }
}

@Composable
private fun Modes() {
    val context = LocalContext.current
    var doing by remember { mutableStateOf<String?>(null) }
    Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
        Home.info.modes.keys.forEach { mode ->
            val done = stringResource(R.string.mode_done, mode)
            FilledTonalButton(
                enabled = doing == null,
                modifier = Modifier.heightIn(min = 52.dp),
                onClick = {
                    doing = mode
                    Home.scope.launch {
                        context.sayProblems(Home.mode(mode), done)
                        doing = null
                    }
                },
            ) {
                if (doing == mode) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
                Text(mode, Modifier.padding(start = if (doing == mode) 8.dp else 0.dp))
            }
        }
    }
}

/** E-mails, siren and recording of all the cameras, each with one switch. */
@Composable
private fun Switches(target: Target, cameras: List<Camera>, open: (String) -> Unit) = Section {
    val context = LocalContext.current
    listOf(Actions.EMAIL, Actions.SIREN_ON_ALARM, Actions.RECORDING).forEach { action ->
        val left = Home.info.leftOut[action].orEmpty()
        val states = cameras.mapNotNull { c -> Home.switches[c.id]?.get(action)?.let { c.id to it } }
        if (Home.switches.isNotEmpty() && states.isEmpty()) return@forEach
        val on = states.count { it.second }
        // A recorder may not let its cameras, whatever they say.
        val lets = { id: String -> Home.lets(id.substringBeforeLast('/'), action) }
        val works = states.any { it.first !in left && it.second && lets(it.first) }
        val stopped = !works && states.any { !lets(it.first) }
        var wanted by remember(states, works) { mutableStateOf<Boolean?>(null) }
        Line(
            stringResource(Names.action(action)),
            detail = when {
                states.isEmpty() -> "…"
                stopped -> stringResource(R.string.general_off)
                on == states.size -> stringResource(R.string.on_in_all)
                on == 0 -> stringResource(R.string.off_in_all)
                else -> stringResource(R.string.on_in_some, on, states.size)
            },
            icon = ICONS[action],
            warn = stopped && on > 0,
            onClick = { open(action) },
        ) {
            Switch(
                checked = wanted ?: works,
                enabled = states.isNotEmpty() && wanted == null,
                onCheckedChange = {
                    wanted = it
                    Home.scope.launch {
                        context.sayProblems(Home.whole(action, it, target))
                        wanted = null
                    }
                },
            )
        }
    }
}

/** The switch that a recorder has over those of its cameras. */
@Composable
private fun General(action: String, devices: Set<String>) {
    val context = LocalContext.current
    devices.forEach { device ->
        val on = Home.general[device]?.get(action) ?: return@forEach
        val name = Home.info.devices.firstOrNull { it.id == device }?.name.orEmpty()
        val detail = stringResource(if (on) R.string.general_detail else R.string.general_off_detail)
        val change = { wanted: Boolean ->
            Home.scope.launch {
                Home.ask(request("set_general", device, action, wanted)).problem?.let { context.say(Names.problem(it)) }
                Home.refresh()
            }
            Unit
        }
        Line(stringResource(R.string.general_of, name), detail = detail, warn = !on, onClick = { change(!on) }) {
            Switch(on, change)
        }
        HorizontalDivider()
    }
}

/** Which cameras: all are marked but those that are always left out. */
@Composable
private fun ActionDialog(action: String, cameras: List<Camera>, close: () -> Unit) {
    val context = LocalContext.current
    val siren = action == Actions.SIREN
    val left = Home.info.leftOut[action].orEmpty()
    val able = cameras.filter { siren || Home.switches[it.id]?.containsKey(action) == true }
    var chosen by remember {
        val on = able.filter { if (siren) it.id !in left && it.online else Home.switches[it.id]?.get(action) == true }
        mutableStateOf(on.map { it.id }.toSet())
    }
    var remembered by remember { mutableStateOf(false) }
    AlertDialog(
        onDismissRequest = close,
        title = { Text(stringResource(if (siren) R.string.siren_which else Names.action(action))) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                if (!siren) General(action, able.map { it.device }.toSet())
                able.forEach { c ->
                    val toggle = { chosen = if (c.id in chosen) chosen - c.id else chosen + c.id }
                    Line(c.name, onClick = toggle) { Checkbox(c.id in chosen, { toggle() }) }
                }
                Line(
                    stringResource(R.string.leave_out),
                    detail = stringResource(R.string.leave_out_detail),
                    onClick = { remembered = !remembered },
                ) { Checkbox(remembered, { remembered = it }) }
            }
        },
        confirmButton = {
            Button(
                enabled = !siren || chosen.isNotEmpty(),
                colors = if (siren) ButtonDefaults.buttonColors(Alarm, Color.White) else ButtonDefaults.buttonColors(),
                onClick = {
                    close()
                    val not = able.map { it.id } - chosen
                    Home.scope.launch {
                        if (remembered) {
                            val others = left.filter { id -> able.none { it.id == id } }
                            Home.ask(request("set_left_out", action, JSONArray(others + not)))
                        }
                        val problems = if (chosen.isEmpty()) emptyMap() else Home.act(action, true, Target.These(chosen.toList()))
                        // Those without a mark are turned off, but the sirens, that were not sounding.
                        val off = if (siren || not.isEmpty()) emptyMap() else Home.act(action, false, Target.These(not))
                        context.sayProblems(problems + off)
                        Home.refresh()
                    }
                },
            ) { Text(stringResource(if (siren) R.string.sound_siren else R.string.save)) }
        },
        dismissButton = { TextButton(close) { Text(stringResource(R.string.cancel)) } },
    )
}

@Composable
private fun CameraCard(camera: Camera) = Surface(
    shape = RoundedCornerShape(16.dp), color = MaterialTheme.colorScheme.surfaceContainerHigh,
    modifier = Modifier.fillMaxWidth(),
) {
    Box(Modifier.clickable { Navigation.go(Place.Live(camera.id)) }) {
        val photo = Home.photos[camera.id]
        Box(Modifier.fillMaxWidth().aspectRatio(16 / 9f), Alignment.Center) {
            if (photo != null) {
                Image(photo, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop, alpha = if (camera.online) 1f else 0.4f)
            }
            if (!camera.online) {
                val problem = Home.info.devices.firstOrNull { it.id == camera.device }?.problem
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    Icon(Icons.Rounded.VideocamOff, null, Modifier.size(40.dp))
                    Text(stringResource(problem?.let { Names.problem(it) } ?: R.string.offline), textAlign = TextAlign.Center)
                }
            }
        }
        Text(
            camera.name, color = Color.White, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis,
            modifier = Modifier.align(Alignment.BottomStart).padding(10.dp).clip(RoundedCornerShape(8.dp))
                .background(Color(0x99000000)).padding(horizontal = 10.dp, vertical = 4.dp),
        )
    }
}

@Composable
fun AddButton(text: Int, onClick: () -> Unit) = FilledTonalButton(onClick, Modifier.fillMaxWidth().heightIn(min = 52.dp)) {
    Icon(Icons.Rounded.Add, null)
    Spacer(Modifier.width(8.dp))
    Text(stringResource(text))
}
