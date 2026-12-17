package com.rajesh.home.ui

import android.Manifest
import android.os.Build
import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.runtime.remember
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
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
import androidx.compose.runtime.SideEffect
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

@OptIn(ExperimentalFoundationApi::class)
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
    val lockSending by viewModel.lockSending.collectAsState()
    val garageBusy by viewModel.garageBusy.collectAsState()
    val garageConfirm by viewModel.garageConfirm.collectAsState()
    var garageOpen by rememberSaveable { mutableStateOf(false) }
    val updateBanner by viewModel.updateBannerState.collectAsState()
    val roomNames by viewModel.roomNames.collectAsState()
    val sceneBusy by viewModel.sceneBusy.collectAsState()
    val sceneResult by viewModel.sceneResult.collectAsState()
    val heartsRain by viewModel.heartsRain.collectAsState()
    val history by viewModel.history.collectAsState()
    val unit = LocalTempUnit.current
    val haptics = LocalHapticFeedback.current
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    var openSerial by rememberSaveable { mutableStateOf<String?>(null) }
    var areaOpen by rememberSaveable { mutableStateOf(false) }
    var nightlightOpen by rememberSaveable { mutableStateOf(false) }
    var openPlug by rememberSaveable { mutableStateOf<String?>(null) }
    val plugBusy by viewModel.plugBusy.collectAsState()
    val nightlight by viewModel.nightlight.collectAsState()
    val nightlightGoodnight by viewModel.nightlightGoodnight.collectAsState()

    // The nightlight needs Bluetooth permission; ask the first time it's used.
    var afterBluetooth by remember { mutableStateOf<(() -> Unit)?>(null) }
    val bluetoothPermission = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        viewModel.nightlightAllowed = hasNightlightPermission(context)
        afterBluetooth?.invoke()
        afterBluetooth = null
    }
    SideEffect { viewModel.nightlightAllowed = hasNightlightPermission(context) }
    val withBluetooth: (() -> Unit) -> Unit = { action ->
        if (hasNightlightPermission(context)) {
            action()
        } else {
            afterBluetooth = action
            bluetoothPermission.launch(nightlightPermissions())
        }
    }

    // Poll only while the screen is visible.
    LaunchedEffect(lifecycleOwner) {
        lifecycleOwner.repeatOnLifecycle(Lifecycle.State.STARTED) {
            viewModel.pollWhileVisible()
        }
    }

    // Ask once for notifications: door, air and pollen alerts arrive that way.
    val notificationPermission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
    LaunchedEffect(Unit) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            notificationPermission.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }

    LaunchedEffect(sceneResult) {
        sceneResult?.let {
            Toast.makeText(context, it, Toast.LENGTH_LONG).show()
            viewModel.clearSceneResult()
        }
    }

    LaunchedEffect(openSerial) {
        openSerial?.let(viewModel::loadHistory)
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
    fun modeOf(zone: HouseZone): RoomMode = pending[zone.serial]?.mode ?: zone.effectiveMode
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
                        Text(
                            "Home",
                            fontSize = 34.sp,
                            fontWeight = FontWeight.Bold,
                            color = HomeColors.Label,
                            // A long press sends hearts to the other phones.
                            modifier = Modifier.combinedClickable(
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                                onClick = {},
                                onLongClick = {
                                    haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                                    viewModel.sendHearts()
                                },
                            ),
                        )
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
                    LockTile(lock = lock, sending = lockSending, onCommand = viewModel::setDoorLock)
                }
            }

            current.garage?.let { garage ->
                fullWidth("garage") {
                    GarageTile(
                        garage = garage,
                        busy = garageBusy,
                        onCommand = viewModel::setGarage,
                        onOpen = { garageOpen = true },
                    )
                }
            }

            current.scenes.forEach { scene ->
                val wide = current.scenes.size % 2 == 1 && scene == current.scenes.last()
                item(key = "scene-${scene.id}", span = { GridItemSpan(if (wide) maxLineSpan else 1) }) {
                    SceneTile(
                        scene = scene,
                        busy = sceneBusy == scene.id,
                        enabled = sceneBusy == null,
                        onRun = {
                            if (scene.nightlight) withBluetooth { viewModel.runScene(scene) } else viewModel.runScene(scene)
                        },
                    )
                }
            }

            // Which part of the house runs: one control beside the scenes.
            if (current.groups.isNotEmpty()) {
                val choices = areaChoices(current, roomNames)
                val onSerials = current.zones.filter { modeOf(it) != RoomMode.Off }.map { it.serial }.toSet()
                fullWidth("area") {
                    AreaTile(
                        choices = choices,
                        currentId = currentArea(choices, onSerials),
                        suggestedId = current.suggestedGroup,
                        onCount = onSerials.size,
                        direction = current.direction,
                        onOpen = { areaOpen = true },
                        onPick = { choice -> viewModel.selectArea(choice.group?.serials.orEmpty()) },
                    )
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

            // After the rooms: the nightlight, when a scene uses one.
            if (current.scenes.any { it.nightlight }) {
                fullWidth("nightlight") {
                    NightlightTile(nightlight) {
                        withBluetooth {
                            nightlightOpen = true
                            viewModel.refreshNightlight()
                        }
                    }
                }
            }

            // Below the nightlight: smart plugs, such as a lamp.
            items(current.plugs, key = { "plug-${it.id}" }, span = { GridItemSpan(maxLineSpan) }) { plug ->
                PlugTile(plug, busy = plugBusy == plug.id) { openPlug = plug.id }
            }

            // Last, below every control: outdoor information.
            current.pollen?.takeIf { it.types.isNotEmpty() }?.let { pollen ->
                fullWidth("outdoors") { SectionTitle("Outdoors") }
                fullWidth("pollen") { PollenTile(pollen) }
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
                direction = current.direction,
                warmUpFirstF = warmUpFirstTarget(current, targetOf(open)),
                busy = open.serial in pending,
                onWarmUp = { on -> viewModel.setWarmUp(open, on) },
                onMode = { mode -> viewModel.setRoomMode(open, mode) },
                onNudge = { delta -> viewModel.nudgeTarget(open, delta) },
                onResume = { viewModel.resumeZone(open) },
                onDismiss = { openSerial = null },
                history = history[open.serial],
            )
        }

        if (current != null && areaOpen) {
            val choices = areaChoices(current, roomNames)
            val onSerials = current.zones.filter { modeOf(it) != RoomMode.Off }.map { it.serial }.toSet()
            AreaSheet(
                choices = choices,
                currentId = currentArea(choices, onSerials),
                suggestedId = current.suggestedGroup,
                direction = current.direction,
                onPick = { choice ->
                    viewModel.selectArea(choice.group?.serials.orEmpty())
                    areaOpen = false
                },
                onDismiss = { areaOpen = false },
            )
        }

        if (nightlightOpen) {
            NightlightSheet(
                ui = nightlight,
                goodnight = nightlightGoodnight,
                onChange = viewModel::setNightlight,
                onSaveForGoodnight = viewModel::saveNightlightForGoodnight,
                onRetry = viewModel::refreshNightlight,
                onChoose = viewModel::chooseNightlight,
                onDismiss = { nightlightOpen = false },
            )
        }

        val garage = current?.garage
        if (garage != null && garageOpen) {
            GarageSheet(
                garage = garage,
                busy = garageBusy,
                onCommand = viewModel::garage,
                onDismiss = { garageOpen = false },
            )
        }
        val pendingGarage = garageConfirm
        if (garage != null && pendingGarage != null) {
            GarageConfirmDialog(
                garage = garage,
                command = pendingGarage,
                onConfirm = { viewModel.confirmGarage(approved = true) },
                onDismiss = { viewModel.confirmGarage(approved = false) },
            )
        }

        val plug = current?.plugs?.firstOrNull { it.id == openPlug }
        if (plug != null) {
            PlugSheet(
                plug = plug,
                busy = plugBusy == plug.id,
                error = commandError,
                onSet = { on -> viewModel.setPlug(plug.id, on) },
                onDismiss = { openPlug = null },
            )
        }

        HeartsRain(heartsRain, viewModel::claimHeartsRain)
    }
}

private fun LazyGridScope.fullWidth(key: String, content: @Composable () -> Unit) {
    item(key = key, span = { GridItemSpan(maxLineSpan) }) { content() }
}

/** The snapshot with this phone's names for rooms in place of the heat pumps' own. */
fun HouseSnapshot.withRoomNames(names: Map<String, String>): HouseSnapshot =
    if (names.isEmpty()) this else copy(zones = zones.map { zone -> names[zone.serial]?.let { zone.copy(name = it) } ?: zone })

/** Off, then the server's groups, each with its rooms by this phone's names. */
private fun areaChoices(house: HouseSnapshot, roomNames: Map<String, String>): List<AreaChoice> {
    val names = house.zones.associate { it.serial to (roomNames[it.serial] ?: it.name) }
    return listOf(AreaChoice("off", "Off", null, emptyList())) +
        house.groups.map { group -> AreaChoice(group.id, group.name, group, group.serials.mapNotNull { names[it] }) }
}

/** The choice whose rooms are exactly the rooms on now: off when none are, null for any other mix. */
private fun currentArea(choices: List<AreaChoice>, onSerials: Set<String>): String? =
    choices.firstOrNull { (it.group?.serials?.toSet() ?: emptySet()) == onSerials }?.id
