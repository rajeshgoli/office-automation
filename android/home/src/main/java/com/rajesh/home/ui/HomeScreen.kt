package com.rajesh.home.ui

import android.widget.Toast
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.repeatOnLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import com.rajesh.oa.core.ui.theme.Amber
import com.rajesh.oa.core.ui.theme.Border
import com.rajesh.oa.core.ui.theme.Red
import com.rajesh.oa.core.ui.theme.TextPrimary
import com.rajesh.oa.core.ui.theme.TextSecondary
import com.rajesh.oa.core.ui.update.UpdateAvailableBanner

@Composable
fun HomeScreen(
    onOpenEnrollment: () -> Unit,
    viewModel: HomeViewModel = viewModel(),
) {
    val snapshot by viewModel.snapshot.collectAsState()
    val loadError by viewModel.loadError.collectAsState()
    val commandError by viewModel.commandError.collectAsState()
    val notEnrolled by viewModel.notEnrolled.collectAsState()
    val busyZone by viewModel.busyZone.collectAsState()
    val lockBusy by viewModel.lockBusy.collectAsState()
    val updateBanner by viewModel.updateBannerState.collectAsState()
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current

    // Poll only while the screen is visible.
    LaunchedEffect(lifecycleOwner) {
        lifecycleOwner.repeatOnLifecycle(Lifecycle.State.STARTED) {
            viewModel.pollWhileVisible()
        }
    }

    LaunchedEffect(updateBanner.error) {
        updateBanner.error?.let {
            Toast.makeText(context, it, Toast.LENGTH_LONG).show()
            viewModel.clearUpdateError()
        }
    }

    val current = snapshot
    val zoneNames = current?.zones?.associate { it.serial to it.name }.orEmpty()

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .statusBarsPadding(),
        contentPadding = androidx.compose.foundation.layout.PaddingValues(16.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        item {
            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                Text(
                    "Home",
                    style = MaterialTheme.typography.headlineMedium,
                    color = TextPrimary,
                    modifier = Modifier.weight(1f),
                )
                IconButton(onClick = onOpenEnrollment) {
                    Text("⚙", style = MaterialTheme.typography.headlineMedium, color = TextPrimary)
                }
            }
        }

        updateBanner.update?.let { update ->
            item {
                UpdateAvailableBanner(
                    versionName = update.versionName,
                    uploadedAt = update.uploadedAt,
                    installing = updateBanner.installing,
                    onDismiss = viewModel::dismissUpdateBanner,
                    onInstall = viewModel::installUpdate,
                )
            }
        }

        commandError?.let { item { Notice(it, Red, onDismiss = viewModel::dismissCommandError) } }

        if (notEnrolled) {
            item {
                Notice(
                    "This phone isn't enrolled. Tap ⚙ and enter a pairing code from Rajesh.",
                    Amber,
                )
            }
        }

        if (current == null) {
            item {
                Text(
                    text = loadError?.let { "Home is unavailable: $it" } ?: "Loading home…",
                    color = TextSecondary,
                    modifier = Modifier.padding(vertical = 48.dp),
                )
            }
            return@LazyColumn
        }

        loadError?.let { item { Notice("Can't reach the server: $it. Showing the last update.", Amber) } }
        current.kumoError?.let { item { Notice("Kumo: $it", Amber) } }
        if (!current.activeControlEnabled) {
            item {
                Notice(
                    "Home automation is in dry-run: zones show what they would do, but only manual changes are sent.",
                    TextSecondary,
                )
            }
        }

        current.lock?.let { lock ->
            item(key = "lock") {
                LockCard(lock = lock, busy = lockBusy, onCommand = viewModel::setDoorLock)
            }
        }

        if (current.zones.isEmpty()) {
            item {
                Text(
                    "No zones yet. The first Kumo read happens within a minute of startup.",
                    color = TextSecondary,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        }
        items(current.zones, key = { "zone-${it.serial}" }) { zone ->
            ZoneCard(
                zone = zone,
                sensors = current.sensors,
                busy = busyZone == zone.serial,
                controlEnabled = current.activeControlEnabled,
                onMode = { mode, setpointC -> viewModel.setZoneMode(zone, mode, setpointC) },
                onSettings = { update -> viewModel.updateZoneSettings(zone, update) },
                onResume = { viewModel.resumeZone(zone) },
            )
        }

        if (current.sensors.isNotEmpty()) {
            item(key = "sensors") {
                HomeCard {
                    SectionLabel("Air monitors")
                    current.sensors.forEachIndexed { index, sensor ->
                        if (index > 0) HorizontalDivider(color = Border)
                        SensorRow(
                            sensor = sensor,
                            zoneName = sensor.zoneSerial?.let { zoneNames[it] },
                            onRename = { name -> viewModel.renameSensor(sensor.mac, name) },
                        )
                    }
                }
            }
        }

        if (current.recentActions.isNotEmpty()) {
            item(key = "actions") {
                HomeCard {
                    SectionLabel("Recent changes")
                    Spacer(Modifier.height(8.dp))
                    Column {
                        current.recentActions.take(12).forEach { ActionRow(it) }
                    }
                }
            }
        }
    }
}
