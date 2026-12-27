package io.github.pablosoage.camgrove.ui

import android.content.Context
import android.widget.Toast
import androidx.annotation.StringRes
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
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.pablosoage.camgrove.Home
import io.github.pablosoage.camgrove.Names
import io.github.pablosoage.camgrove.R

private val Light = lightColorScheme(
    primary = Color(0xff155e63), onPrimary = Color.White, primaryContainer = Color(0xffcfe9ea),
    onPrimaryContainer = Color(0xff06282b), secondary = Color(0xff8a5a00), onSecondary = Color.White,
    secondaryContainer = Color(0xffffe2b0), onSecondaryContainer = Color(0xff2c1c00),
    background = Color(0xfffffbf5), onBackground = Color(0xff1b1c1a), surface = Color(0xfffffbf5),
    onSurface = Color(0xff1b1c1a), surfaceContainerLow = Color(0xfff7f1e6), surfaceContainer = Color(0xfff3ecdf),
    surfaceContainerHigh = Color(0xffede6d8), surfaceContainerHighest = Color(0xffe7dfd0),
    surfaceVariant = Color(0xffe7dfd0), onSurfaceVariant = Color(0xff4b473d), error = Color(0xffb3261e),
)
private val Dark = darkColorScheme(
    primary = Color(0xff8fd3d6), onPrimary = Color(0xff00363a), primaryContainer = Color(0xff124b50),
    onPrimaryContainer = Color(0xffcfe9ea), secondary = Color(0xffffb545), onSecondary = Color(0xff432c00),
    secondaryContainer = Color(0xff5c3f00), onSecondaryContainer = Color(0xffffdeaa),
    background = Color(0xff0f1719), onBackground = Color(0xffe2e3e0), surface = Color(0xff0f1719),
    onSurface = Color(0xffe2e3e0), surfaceContainerLow = Color(0xff162123), surfaceContainer = Color(0xff1a2628),
    surfaceContainerHigh = Color(0xff243133), surfaceContainerHighest = Color(0xff2f3c3e),
    surfaceVariant = Color(0xff2f3c3e), onSurfaceVariant = Color(0xffc0c8c8), error = Color(0xffffb4ab),
)

@Composable
fun Theme(content: @Composable () -> Unit) =
    MaterialTheme(if (isSystemInDarkTheme()) Dark else Light, content = content)

/** Where the user is. */
sealed interface Place {
    data object Main : Place
    data class Live(val camera: String) : Place
    data class Wall(val group: String?) : Place
    data class Recorded(val camera: String, val start: String, val end: String) : Place
    data class Recordings(val camera: String) : Place
    data class CameraSettings(val camera: String) : Place
    data class Documents(val camera: String) : Place
    data class Document(val camera: String, val name: String, val canWrite: Boolean) : Place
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
    colors = CardDefaults.cardColors(MaterialTheme.colorScheme.surfaceContainer),
    modifier = Modifier.fillMaxWidth(),
) {
    Column(Modifier.padding(vertical = 8.dp)) {
        if (title != null) {
            Text(
                title, Modifier.padding(horizontal = 16.dp, vertical = 6.dp),
                style = MaterialTheme.typography.titleMedium, color = MaterialTheme.colorScheme.primary,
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
    onClick: (() -> Unit)? = null,
    end: @Composable () -> Unit = {},
) = Row(
    modifier.fillMaxWidth().then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
        .heightIn(min = 56.dp).padding(PaddingValues(horizontal = 16.dp, vertical = 8.dp)),
    verticalAlignment = Alignment.CenterVertically,
    horizontalArrangement = Arrangement.spacedBy(14.dp),
) {
    if (icon != null) Icon(icon, null, Modifier.size(26.dp), tint = MaterialTheme.colorScheme.primary)
    Column(Modifier.weight(1f)) {
        Text(title, style = MaterialTheme.typography.bodyLarge)
        if (detail != null) {
            Text(detail, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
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
