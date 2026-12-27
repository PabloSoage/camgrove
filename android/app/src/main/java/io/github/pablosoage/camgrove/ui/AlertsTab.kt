package io.github.pablosoage.camgrove.ui

import android.text.format.DateUtils
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import io.github.pablosoage.camgrove.Alert
import io.github.pablosoage.camgrove.Alerts
import io.github.pablosoage.camgrove.Home
import io.github.pablosoage.camgrove.Names
import io.github.pablosoage.camgrove.R

/** What the cameras saw, with its photo. */
@Composable
fun AlertsTab() {
    var open by remember { mutableStateOf<Alert?>(null) }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        item("quiet") { Quiet() }
        if (Home.alerts.isEmpty()) item("none") { Text(stringResource(R.string.no_alerts), Modifier.padding(24.dp)) }
        items(Home.alerts, key = { it.id }) { AlertRow(it) { open = it } }
    }
    open?.let { alert ->
        Dialog({ open = null }) {
            val photo = alertPhoto(alert.id)
            Column(Modifier.clip(RoundedCornerShape(18.dp)).background(MaterialTheme.colorScheme.surface)) {
                photo?.let {
                    Image(it, null, Modifier.fillMaxWidth().aspectRatio(it.width.toFloat() / it.height))
                }
                Text(
                    alert.name + "\n" + alert.seen.map { stringResource(Names.seen(it)) }.joinToString(", "),
                    Modifier.padding(16.dp), style = MaterialTheme.typography.titleMedium,
                )
                Row(Modifier.fillMaxWidth().padding(8.dp), Arrangement.End) {
                    TextButton({ open = null; Navigation.go(Place.Recordings(alert.camera)) }) {
                        Text(stringResource(R.string.recordings))
                    }
                    TextButton({ open = null; Navigation.go(Place.Live(alert.camera)) }) { Text(stringResource(R.string.live)) }
                }
            }
        }
    }
}

/** Silence for a while, for when the garden is full of friends. */
@Composable
private fun Quiet() {
    var until by remember { mutableLongStateOf(Alerts.quietUntil) }
    val now = System.currentTimeMillis()
    val quiet = until > now
    fun set(value: Long) {
        until = value
        Alerts.quietUntil = value
    }
    Section {
        Line(
            stringResource(if (quiet) R.string.quiet_until else R.string.quiet),
            detail = if (quiet) DateUtils.formatDateTime(LocalContext.current, until, DateUtils.FORMAT_SHOW_TIME) else null,
        ) {
            if (quiet) {
                TextButton({ set(0) }) { Text(stringResource(R.string.end_quiet)) }
            } else {
                listOf(1, 8).forEach { h -> TextButton({ set(now + h * 3_600_000L) }) { Text("$h h") } }
            }
        }
    }
}

@Composable
private fun alertPhoto(id: Long): ImageBitmap? {
    val photo by produceState<ImageBitmap?>(null, id) { value = Home.alertPhoto(id)?.asImageBitmap() }
    return photo
}

@Composable
private fun AlertRow(alert: Alert, onClick: () -> Unit) = Row(
    Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(MaterialTheme.colorScheme.surfaceContainer)
        .clickable(onClick = onClick),
    Arrangement.spacedBy(14.dp), Alignment.CenterVertically,
) {
    Box(Modifier.width(136.dp).aspectRatio(16 / 9f).background(MaterialTheme.colorScheme.surfaceContainerHighest)) {
        alertPhoto(alert.id)?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
    }
    Column(Modifier.weight(1f).padding(end = 12.dp)) {
        Text(stringResource(Names.seen(alert.what)), style = MaterialTheme.typography.titleMedium)
        Text(alert.name, style = MaterialTheme.typography.bodyMedium)
        Text(
            DateUtils.getRelativeDateTimeString(
                LocalContext.current, alert.at, DateUtils.MINUTE_IN_MILLIS, DateUtils.WEEK_IN_MILLIS, 0,
            ).toString(),
            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}
