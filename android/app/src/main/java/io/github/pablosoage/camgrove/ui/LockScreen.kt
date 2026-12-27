package io.github.pablosoage.camgrove.ui

import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import io.github.pablosoage.camgrove.Lock
import io.github.pablosoage.camgrove.R

/** What is seen until the owner opens the app. It asks by itself; the button is to ask again. */
@Composable
fun LockScreen() {
    val activity = LocalActivity.current ?: return
    LifecycleResumeEffect(Unit) {
        Lock.openAlone(activity)
        onPauseOrDispose {}
    }
    Surface(Modifier.fillMaxSize()) {
        Column(verticalArrangement = Arrangement.spacedBy(24.dp, Alignment.CenterVertically), horizontalAlignment = Alignment.CenterHorizontally) {
            Icon(Icons.Rounded.Lock, null, Modifier.size(72.dp), tint = MaterialTheme.colorScheme.primary)
            Button({ Lock.open(activity) }) { Text(stringResource(R.string.unlock)) }
        }
    }
}
