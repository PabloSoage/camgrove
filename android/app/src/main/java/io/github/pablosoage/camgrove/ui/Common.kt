package io.github.pablosoage.camgrove.ui

import android.content.Context
import android.widget.Toast
import androidx.annotation.StringRes
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.pablosoage.camgrove.Home
import io.github.pablosoage.camgrove.Names
import io.github.pablosoage.camgrove.R
import io.github.pablosoage.camgrove.Target

/** The same colours as in the other programs: grey, and the green of the icon only for what is on or can be touched. */
private val Light = lightColorScheme(
    primary = Color(0xff1f7a58), onPrimary = Color.White, primaryContainer = Color(0xffdcefe6),
    onPrimaryContainer = Color(0xff0f4632), secondary = Color(0xff1f7a58), onSecondary = Color.White,
    secondaryContainer = Color(0xffdcefe6), onSecondaryContainer = Color(0xff0f4632),
    background = Color(0xfff5f7f6), onBackground = Color(0xff14201b), surface = Color(0xfff5f7f6),
    onSurface = Color(0xff14201b), surfaceContainerLow = Color.White, surfaceContainer = Color.White,
    surfaceContainerHigh = Color.White, surfaceContainerHighest = Color(0xffe8edea),
    surfaceVariant = Color(0xffe8edea), onSurfaceVariant = Color(0xff5f6e68), outline = Color(0xff93a09b),
    outlineVariant = Color(0xffe1e7e4), error = Color(0xffc0372c), errorContainer = Color(0xfffbe6e4),
    onErrorContainer = Color(0xffa52a20),
)
private val Dark = darkColorScheme(
    primary = Color(0xff56b98f), onPrimary = Color(0xff07130e), primaryContainer = Color(0xff1b3a2f),
    onPrimaryContainer = Color(0xffbfe8d6), secondary = Color(0xff56b98f), onSecondary = Color(0xff07130e),
    secondaryContainer = Color(0xff1b3a2f), onSecondaryContainer = Color(0xffbfe8d6),
    background = Color(0xff101413), onBackground = Color(0xffe9eeec), surface = Color(0xff101413),
    onSurface = Color(0xffe9eeec), surfaceContainerLow = Color(0xff181d1b), surfaceContainer = Color(0xff181d1b),
    surfaceContainerHigh = Color(0xff1c2220), surfaceContainerHighest = Color(0xff262d2a),
    surfaceVariant = Color(0xff262d2a), onSurfaceVariant = Color(0xff93a09b), outline = Color(0xff5f6e68),
    outlineVariant = Color(0xff272e2b), error = Color(0xffef7a6f), errorContainer = Color(0xff3a1c1a),
    onErrorContainer = Color(0xffef7a6f),
)

/** What makes noise, once it does. */
val Alarm = Color(0xffc0372c)

@Composable
fun Theme(content: @Composable () -> Unit) =
    MaterialTheme(if (isSystemInDarkTheme()) Dark else Light, content = content)

/** Where the user is. */
sealed interface Place {
    data object Main : Place
    data class Live(val camera: String) : Place
    data class Wall(val target: Target) : Place
    data class Recorded(val camera: String, val start: String, val end: String) : Place
    data class Recordings(val camera: String) : Place
    data class CameraSettings(val camera: String) : Place
    data class Documents(val camera: String) : Place
    data class Document(val camera: String, val name: String, val canWrite: Boolean) : Place
    data class Detection(val camera: String) : Place
    data class Device(val id: String) : Place
    data class Users(val device: String) : Place
    data object AddCamera : Place
    data class Groups(val name: String?) : Place
    data class Mode(val name: String?) : Place
    data class Guard(val name: String?) : Place
    data object AlertModes : Place
    data object Hub : Place
}

object Navigation {
    val stack = mutableStateListOf<Place>(Place.Main)
    val here: Place get() = stack.last()
    fun go(to: Place) {
        if (here != to) stack.add(to)
    }

    fun back() {
        if (stack.size > 1) stack.removeAt(stack.lastIndex)
    }

    /** From a notification: back goes to the start. */
    fun only(to: Place) {
        while (stack.size > 1) stack.removeAt(stack.lastIndex)
        go(to)
    }
}

fun Context.say(@StringRes text: Int) = say(getString(text))

fun Context.say(text: String) = Toast.makeText(this, text, Toast.LENGTH_LONG).show()

/** Says which cameras could not, and why. */
fun Context.sayProblems(problems: Map<String, String>, good: String? = null) = when {
    problems.isEmpty() -> good?.let { say(it) }
    else -> say(
        problems.entries.joinToString("\n") { (id, p) ->
            val why = getString(Names.problem(p))
            if (id.isEmpty()) why else "${Home.info.name(id)}: $why"
        },
    )
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Page(title: String, scroll: Boolean = true, content: @Composable ColumnScope.() -> Unit) = Scaffold(
    topBar = {
        TopAppBar(
            title = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
            navigationIcon = {
                IconButton(onClick = Navigation::back) {
                    Icon(Icons.AutoMirrored.Rounded.ArrowBack, stringResource(R.string.back))
                }
            },
        )
    },
) { padding ->
    // What is below the keyboard can be reached.
    val base = Modifier.fillMaxSize().padding(padding).consumeWindowInsets(padding).imePadding()
    Column(
        (if (scroll) base.verticalScroll(rememberScrollState()) else base).padding(horizontal = 16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
        content = content,
    )
}

@Composable
fun Section(title: String? = null, content: @Composable ColumnScope.() -> Unit) = Card(
    shape = RoundedCornerShape(16.dp),
    border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
    colors = CardDefaults.cardColors(MaterialTheme.colorScheme.surfaceContainer),
    modifier = Modifier.fillMaxWidth(),
) {
    Column(Modifier.padding(vertical = 8.dp)) {
        if (title != null) {
            Text(
                title, Modifier.padding(horizontal = 16.dp, vertical = 6.dp),
                style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold,
            )
        }
        content()
    }
}

/** A line that is touched as a whole: easier with big fingers. */
@Composable
fun Line(
    title: String,
    modifier: Modifier = Modifier,
    detail: String? = null,
    icon: ImageVector? = null,
    warn: Boolean = false,
    onClick: (() -> Unit)? = null,
    end: @Composable () -> Unit = {},
) = Row(
    modifier.fillMaxWidth().then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
        .heightIn(min = 56.dp).padding(PaddingValues(horizontal = 16.dp, vertical = 8.dp)),
    verticalAlignment = Alignment.CenterVertically,
    horizontalArrangement = Arrangement.spacedBy(14.dp),
) {
    if (icon != null) Icon(icon, null, Modifier.size(22.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
    Column(Modifier.weight(1f)) {
        Text(title, style = MaterialTheme.typography.bodyLarge)
        if (detail != null) {
            val color = with(MaterialTheme.colorScheme) { if (warn) error else onSurfaceVariant }
            Text(detail, style = MaterialTheme.typography.bodySmall, color = color)
        }
    }
    end()
}

@Composable
fun SwitchLine(
    title: String,
    on: Boolean,
    detail: String? = null,
    icon: ImageVector? = null,
    enabled: Boolean = true,
    onChange: (Boolean) -> Unit,
) = Line(title, detail = detail, icon = icon, onClick = { if (enabled) onChange(!on) }) {
    Switch(on, onChange, enabled = enabled)
}
