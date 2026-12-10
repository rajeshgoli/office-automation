package com.rajesh.home.ui

import android.widget.Toast
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.repeatOnLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import com.rajesh.home.data.HouseSnapshot
import com.rajesh.home.data.HouseZone
import com.rajesh.home.data.RoomMode

@Composable
fun HomeScreen(
    onOpenSettings: () -> Unit,
    viewModel: HomeViewModel = viewModel(),
) {
    val snapshot by viewModel.snapshot.collectAsState()
    val loadError by viewModel.loadError.collectAsState()
    val commandError by viewModel.commandError.collectAsState()
    val notEnrolled by viewModel.notEnrolled.collectAsState()
    val pending by viewModel.pending.collectAsState()
    val lockBusy by viewModel.lockBusy.collectAsState()
    val updateBanner by viewModel.updateBannerState.collectAsState()
    val roomNames by viewModel.roomNames.collectAsState()
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    var openSerial by rememberSaveable { mutableStateOf<String?>(null) }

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

    // This phone's room names replace the heat pumps' own everywhere below.
    val current = snapshot?.withRoomNames(roomNames)
    // A change not yet confirmed by the server shows straight away.
    fun modeOf(zone: HouseZone): RoomMode = pending[zone.serial]?.mode ?: zone.settings.roomMode
    fun targetOf(zone: HouseZone): Int = pending[zone.serial]?.targetTempF ?: zone.settings.targetTempF

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(
                Brush.verticalGradient(
                    0f to HomeColors.BackgroundTop,
                    0.35f to HomeColors.Background,
                ),
            ),
    ) {
        LazyVerticalGrid(
            columns = GridCells.Fixed(2),
            modifier = Modifier
                .fillMaxSize()
                .statusBarsPadding(),
            contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 32.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            fullWidth("header") {
                Row(verticalAlignment = Alignment.Top, modifier = Modifier.fillMaxWidth()) {
                    Column(
                        Modifier
                            .weight(1f)
                            .padding(start = 4.dp, top = 12.dp, bottom = 4.dp),
                    ) {
                        Text("Home", fontSize = 34.sp, fontWeight = FontWeight.Bold, color = HomeColors.Label)
                        current?.let { house ->
                            val summary = houseSummary(house.lock, house.zones)
                            if (summary.isNotEmpty()) {
                                Text(summary, fontSize = 15.sp, color = HomeColors.Secondary)
                            }
                        }
                    }
                    IconButton(onClick = onOpenSettings, modifier = Modifier.padding(top = 8.dp)) {
                        Icon(Icons.Rounded.Settings, contentDescription = "Settings", tint = HomeColors.Secondary)
                    }
                }
            }

            updateBanner.update?.let { update ->
                fullWidth("update") {
                    UpdateTile(
                        versionName = update.versionName,
                        installing = updateBanner.installing,
                        onInstall = viewModel::installUpdate,
                        onDismiss = viewModel::dismissUpdateBanner,
                    )
                }
            }

            commandError?.let { message ->
                fullWidth("command-error") {
                    Notice(message, HomeColors.Alert, onDismiss = viewModel::dismissCommandError)
                }
            }

            if (notEnrolled) {
                fullWidth("not-enrolled") {
                    Notice("This phone isn't connected any more. Tap ⚙ and pair it again.", HomeColors.Heat)
                }
            }

            if (current == null) {
                fullWidth("loading") {
                    Text(
                        text = if (loadError != null) "Can't reach home right now." else "Loading…",
                        fontSize = 17.sp,
                        color = HomeColors.Secondary,
                        textAlign = TextAlign.Center,
                        modifier = Modifier.padding(vertical = 64.dp),
                    )
                }
                return@LazyVerticalGrid
            }

            if (loadError != null && !notEnrolled) {
                fullWidth("offline") {
                    Notice("Can't reach home right now. Showing the last update.", HomeColors.Heat)
                }
            }
            if (current.kumoError != null) {
                fullWidth("kumo") {
                    Notice("The heat pumps aren't responding right now.", HomeColors.Heat)
                }
            }
            if (!current.activeControlEnabled) {
                fullWidth("dry-run") {
                    Notice("Automatic climate is paused on the server.", HomeColors.Secondary)
                }
            }

            current.lock?.let { lock ->
                fullWidth("lock") {
                    LockTile(lock = lock, busy = lockBusy, onCommand = viewModel::setDoorLock)
                }
            }

            if (current.zones.isNotEmpty()) {
                fullWidth("climate") { SectionTitle("Climate") }

                // The server puts the room used most first.
                items(current.zones, key = { "zone-${it.serial}" }) { zone ->
                    RoomTile(
                        zone = zone,
                        mode = modeOf(zone),
                        targetF = targetOf(zone),
                        onToggle = { viewModel.toggleRoom(zone) },
                        onOpen = { openSerial = zone.serial },
                    )
                }
            }
        }

        val open = current?.zones?.firstOrNull { it.serial == openSerial }
        if (current != null && open != null) {
            RoomSheet(
                zone = open,
                mode = modeOf(open),
                targetF = targetOf(open),
                bandHalfWidthF = current.bandHalfWidthF,
                minTargetF = current.minTargetTempF,
                maxTargetF = current.maxTargetTempF,
                onMode = { mode -> viewModel.setRoomMode(open, mode) },
                onNudge = { delta -> viewModel.nudgeTarget(open, delta) },
                onResume = { viewModel.resumeZone(open) },
                onDismiss = { openSerial = null },
            )
        }
    }
}

private fun LazyGridScope.fullWidth(key: String, content: @Composable () -> Unit) {
    item(key = key, span = { GridItemSpan(maxLineSpan) }) { content() }
}

/** The snapshot with this phone's names for rooms in place of the heat pumps' own. */
fun HouseSnapshot.withRoomNames(names: Map<String, String>): HouseSnapshot =
    if (names.isEmpty()) this else copy(zones = zones.map { zone -> names[zone.serial]?.let { zone.copy(name = it) } ?: zone })
