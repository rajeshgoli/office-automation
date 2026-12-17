package com.rajesh.home.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AcUnit
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Air
import androidx.compose.material.icons.rounded.Grain
import androidx.compose.material.icons.rounded.Garage
import androidx.compose.material.icons.rounded.LocalFireDepartment
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material.icons.rounded.LockOpen
import androidx.compose.material.icons.rounded.PowerSettingsNew
import androidx.compose.material.icons.rounded.Remove
import androidx.compose.material.icons.rounded.SystemUpdate
import androidx.compose.material.icons.rounded.Thermostat
import androidx.compose.material.icons.rounded.WaterDrop
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.rajesh.home.data.HouseGarage
import com.rajesh.home.data.HouseLock
import com.rajesh.home.data.WarmUp
import com.rajesh.home.data.HouseZone
import com.rajesh.home.data.RoomMode
import com.rajesh.home.data.ZoneHistory

private val TileShape = RoundedCornerShape(22.dp)

// --- Shared pieces -----------------------------------------------------------

@Composable
fun Tile(
    modifier: Modifier = Modifier,
    color: Color = HomeColors.Tile,
    onClick: (() -> Unit)? = null,
    content: @Composable () -> Unit,
) {
    val background by animateColorAsState(color, label = "tile")
    Box(
        modifier = modifier
            .clip(TileShape)
            .background(background)
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .padding(16.dp),
    ) { content() }
}

@Composable
private fun IconBadge(icon: ImageVector, tint: Color, background: Color, size: Dp = 38.dp) {
    Box(
        modifier = Modifier
            .size(size)
            .clip(CircleShape)
            .background(background),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(size * 0.55f))
    }
}

@Composable
internal fun RoundButton(
    icon: ImageVector,
    description: String,
    enabled: Boolean,
    size: Dp = 44.dp,
    background: Color = HomeColors.TileRaised,
    tint: Color = HomeColors.Label,
    onClick: () -> Unit,
) {
    Box(
        modifier = Modifier
            .size(size)
            .clip(CircleShape)
            .background(background.copy(alpha = if (enabled) 1f else 0.4f))
            .clickable(enabled = enabled, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            icon,
            contentDescription = description,
            tint = tint.copy(alpha = if (enabled) 1f else 0.4f),
            modifier = Modifier.size(size * 0.5f),
        )
    }
}

@Composable
fun Notice(text: String, color: Color, onDismiss: (() -> Unit)? = null) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(16.dp))
            .background(color.copy(alpha = 0.14f))
            .padding(start = 16.dp, end = 4.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text,
            fontSize = 14.sp,
            color = color,
            modifier = Modifier
                .weight(1f)
                .padding(vertical = 6.dp),
        )
        if (onDismiss != null) {
            TextButton(onClick = onDismiss) { Text("OK", color = color, fontWeight = FontWeight.SemiBold) }
        }
    }
}

@Composable
fun SectionTitle(text: String) {
    Text(
        text,
        fontSize = 20.sp,
        fontWeight = FontWeight.Bold,
        color = HomeColors.Label,
        modifier = Modifier.padding(start = 4.dp, top = 8.dp),
    )
}

/** A new version of the app is ready: one line and an Update button. */
@Composable
fun UpdateTile(versionName: String, installing: Boolean, onInstall: () -> Unit, onDismiss: () -> Unit) {
    Tile(modifier = Modifier.fillMaxWidth()) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            IconBadge(
                icon = Icons.Rounded.SystemUpdate,
                tint = Color.White,
                background = HomeColors.Cool,
                size = 44.dp,
            )
            Spacer(Modifier.width(14.dp))
            Column(Modifier.weight(1f)) {
                Text("Update available", fontSize = 17.sp, fontWeight = FontWeight.SemiBold, color = HomeColors.Label)
                Text(
                    if (installing) "Downloading…" else "Version $versionName",
                    fontSize = 14.sp,
                    color = HomeColors.Secondary,
                )
                if (!installing) {
                    Text(
                        "Not now",
                        fontSize = 14.sp,
                        color = HomeColors.Secondary,
                        modifier = Modifier
                            .padding(top = 2.dp)
                            .clickable(onClick = onDismiss),
                    )
                }
            }
            if (installing) {
                CircularProgressIndicator(modifier = Modifier.size(22.dp), strokeWidth = 2.dp, color = HomeColors.Label)
            } else {
                PillAction("Update", background = HomeColors.Cool, color = Color.White, onClick = onInstall)
            }
        }
    }
}

// --- Front door ----------------------------------------------------------------

@Composable
fun LockTile(lock: HouseLock, sending: Boolean?, onCommand: (unlock: Boolean) -> Unit) {
    var confirmUnlock by remember { mutableStateOf(false) }
    val locked = lock.locked
    val name = lock.name ?: "Front Door"
    val lowBattery = lock.batteryPercent != null && lock.batteryPercent <= 25
    val status = lockStatus(lock, sending)
    val settled = sending == null && (locked == false || (locked == true && lock.confirmed))
    val since = lock.stateChangedAt?.takeIf { settled }?.let { " since ${timeOf(it)}" }.orEmpty()

    Tile(
        modifier = Modifier.fillMaxWidth(),
        color = if (locked == false) HomeColors.TileActive else HomeColors.Tile,
    ) {
        val onLight = locked == false
        Row(verticalAlignment = Alignment.CenterVertically) {
            IconBadge(
                icon = if (locked == false) Icons.Rounded.LockOpen else Icons.Rounded.Lock,
                tint = Color.White,
                background = when (locked) {
                    true -> HomeColors.Locked
                    false -> HomeColors.Unlocked
                    null -> HomeColors.TileRaised
                },
                size = 44.dp,
            )
            Spacer(Modifier.width(14.dp))
            Column(Modifier.weight(1f)) {
                Text(
                    name,
                    fontSize = 17.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = if (onLight) HomeColors.LabelDark else HomeColors.Label,
                )
                Text(
                    status + since,
                    fontSize = 14.sp,
                    color = if (onLight) HomeColors.SecondaryDark else HomeColors.Secondary,
                )
                if (lowBattery) {
                    Text(
                        "Batteries low (${lock.batteryPercent}%)",
                        fontSize = 13.sp,
                        color = HomeColors.Alert,
                    )
                }
            }
            if (sending != null) {
                CircularProgressIndicator(
                    modifier = Modifier.size(22.dp),
                    strokeWidth = 2.dp,
                    color = if (onLight) HomeColors.LabelDark else HomeColors.Label,
                )
            } else {
                // There is always something to press: both when the state is unknown.
                Column(horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (locked != true) {
                        PillAction("Lock", background = HomeColors.Locked, color = Color.White) { onCommand(false) }
                    }
                    if (locked != false && lock.allowUnlock) {
                        PillAction("Unlock", background = HomeColors.TileRaised, color = HomeColors.Label) {
                            confirmUnlock = true
                        }
                    }
                }
            }
        }
    }

    if (confirmUnlock) {
        AlertDialog(
            onDismissRequest = { confirmUnlock = false },
            containerColor = HomeColors.TileRaised,
            title = { Text("Unlock $name?", color = HomeColors.Label) },
            text = { Text("Anyone at the door will be able to open it.", color = HomeColors.Secondary) },
            confirmButton = {
                TextButton(onClick = {
                    confirmUnlock = false
                    onCommand(true)
                }) { Text("Unlock", color = HomeColors.Unlocked, fontWeight = FontWeight.SemiBold) }
            },
            dismissButton = {
                TextButton(onClick = { confirmUnlock = false }) { Text("Cancel", color = HomeColors.Label) }
            },
        )
    }
}

// --- Garage --------------------------------------------------------------------

@Composable
fun GarageTile(garage: HouseGarage, busy: Boolean, onCommand: (action: String) -> Unit, onOpen: () -> Unit) {
    var confirmClose by remember { mutableStateOf(false) }
    val state = garage.state.takeIf { garage.online }
    val status = when {
        busy -> "Sending…"
        !garage.online -> "Not responding"
        state == "open" -> garage.position?.takeIf { it in 1..99 }?.let { "Open $it%" } ?: "Open"
        state == "closed" -> "Closed"
        state == "opening" -> "Opening…"
        state == "closing" -> "Closing…"
        state == "stopped" -> garage.position?.let { "Stopped, $it% open" } ?: "Stopped"
        else -> "Checking…"
    }
    val open = state != null && state != "closed"
    val onLight = open

    Tile(
        modifier = Modifier.fillMaxWidth(),
        color = if (open) HomeColors.TileActive else HomeColors.Tile,
        onClick = onOpen,
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            IconBadge(
                icon = Icons.Rounded.Garage,
                tint = Color.White,
                background = when {
                    state == null -> HomeColors.TileRaised
                    open -> HomeColors.Unlocked
                    else -> HomeColors.Locked
                },
                size = 44.dp,
            )
            Spacer(Modifier.width(14.dp))
            Column(Modifier.weight(1f)) {
                Text(
                    garage.name,
                    fontSize = 17.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = if (onLight) HomeColors.LabelDark else HomeColors.Label,
                )
                Text(
                    status,
                    fontSize = 14.sp,
                    color = if (onLight) HomeColors.SecondaryDark else HomeColors.Secondary,
                )
                if (garage.online && garage.obstruction == true) {
                    Text("Something is in the door's way", fontSize = 13.sp, color = HomeColors.Alert)
                }
            }
            // Stop and open stay on hand while the door moves, even while
            // another command is sending, so a close can be undone at once.
            when {
                state == "closing" -> Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    PillAction("Open", background = HomeColors.Unlocked, color = Color.White) { onCommand("open") }
                    PillAction("Stop", background = HomeColors.Alert, color = Color.White) { onCommand("stop") }
                }
                state == "opening" ->
                    PillAction("Stop", background = HomeColors.Alert, color = Color.White) { onCommand("stop") }
                busy -> CircularProgressIndicator(
                    modifier = Modifier.size(22.dp),
                    strokeWidth = 2.dp,
                    color = if (onLight) HomeColors.LabelDark else HomeColors.Label,
                )
                state == "closed" || state == "stopped" ->
                    PillAction("Open", background = HomeColors.TileRaised, color = HomeColors.Label) { onCommand("open") }
                state == "open" ->
                    PillAction("Close", background = HomeColors.Locked, color = Color.White) { confirmClose = true }
            }
        }
    }

    if (confirmClose) {
        AlertDialog(
            onDismissRequest = { confirmClose = false },
            containerColor = HomeColors.TileRaised,
            title = { Text("Close the ${garage.name.lowercase()}?", color = HomeColors.Label) },
            text = {
                Text(
                    "Make sure nothing is under the door. The opener still stops if its safety sensors see something.",
                    color = HomeColors.Secondary,
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    confirmClose = false
                    onCommand("close")
                }) { Text("Close", color = HomeColors.Locked, fontWeight = FontWeight.SemiBold) }
            },
            dismissButton = {
                TextButton(onClick = { confirmClose = false }) { Text("Cancel", color = HomeColors.Label) }
            },
        )
    }
}

@Composable
private fun PillAction(label: String, background: Color, color: Color, onClick: () -> Unit) {
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(50))
            .background(background)
            .clickable(onClick = onClick)
            .padding(horizontal = 18.dp, vertical = 9.dp),
    ) {
        Text(label, color = color, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
    }
}

// --- Rooms ---------------------------------------------------------------------

private fun activityIcon(zone: HouseZone, mode: RoomMode): ImageVector = when {
    zone.activity == "heating" -> Icons.Rounded.LocalFireDepartment
    zone.activity == "cooling" -> Icons.Rounded.AcUnit
    mode != RoomMode.Off -> Icons.Rounded.Thermostat
    else -> Icons.Rounded.PowerSettingsNew
}

/** Running rooms get a light tile, like a light that's on. */
private fun isRunning(zone: HouseZone): Boolean =
    zone.activity == "heating" || zone.activity == "cooling"

@Composable
private fun RoomBadge(zone: HouseZone, mode: RoomMode, size: Dp = 38.dp, onToggle: (() -> Unit)? = null) {
    val running = isRunning(zone)
    val accent = when {
        zone.activity == "cooling" -> HomeColors.Cool
        zone.activity == "heating" -> HomeColors.Heat
        else -> modeColor(mode)
    }
    val badge = @Composable {
        IconBadge(
            icon = activityIcon(zone, mode),
            tint = when {
                running -> Color.White
                mode == RoomMode.Off -> HomeColors.Secondary
                else -> accent
            },
            background = when {
                running -> accent
                else -> HomeColors.TileRaised
            },
            size = size,
        )
    }
    if (onToggle == null) {
        badge()
    } else {
        // A bigger touch target than the badge itself, like a light's icon in a home app.
        Box(
            modifier = Modifier
                .offset(x = (-6).dp, y = (-6).dp)
                .clip(CircleShape)
                .clickable(enabled = zone.connected, onClickLabel = if (mode == RoomMode.Off) "Turn on" else "Turn off") {
                    onToggle()
                }
                .padding(6.dp),
        ) { badge() }
    }
}

/** A room in the grid: tap the icon to turn it on or off, anywhere else for its controls. */
@Composable
fun RoomTile(zone: HouseZone, mode: RoomMode, targetF: Int, onToggle: () -> Unit, onOpen: () -> Unit) {
    val running = isRunning(zone)
    val unit = LocalTempUnit.current
    Tile(
        modifier = Modifier
            .fillMaxWidth()
            .aspectRatio(1f),
        color = if (running) HomeColors.TileActive else HomeColors.Tile,
        onClick = onOpen,
    ) {
        Column(Modifier.fillMaxHeight()) {
            Row(verticalAlignment = Alignment.Top) {
                RoomBadge(zone, mode, onToggle = onToggle)
                Spacer(Modifier.weight(1f))
                Text(
                    roomTemp(zone.temperatureC, unit),
                    fontSize = 28.sp,
                    fontWeight = FontWeight.Light,
                    color = if (running) HomeColors.LabelDark else HomeColors.Label,
                )
            }
            Spacer(Modifier.weight(1f))
            Text(
                zone.name,
                fontSize = 15.sp,
                fontWeight = FontWeight.SemiBold,
                color = if (running) HomeColors.LabelDark else HomeColors.Label,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                roomStatus(zone, mode, targetF, unit),
                fontSize = 13.sp,
                color = if (running) HomeColors.SecondaryDark else HomeColors.Secondary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            AirLine(zone, onLight = running)
        }
    }
}

/** Freshness and dust at a glance; rooms without a fresh reading show nothing. */
@Composable
private fun AirLine(zone: HouseZone, onLight: Boolean) {
    val reading = zone.reading
    val levels = listOfNotNull(
        freshness(reading?.co2Ppm),
        particles(reading?.pm25, reading?.pm10),
    )
    Row(
        modifier = Modifier
            .padding(top = 6.dp)
            .height(16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        levels.forEachIndexed { index, level ->
            if (index > 0) Spacer(Modifier.width(10.dp))
            Box(
                Modifier
                    .size(7.dp)
                    .clip(CircleShape)
                    .background(level.color),
            )
            Spacer(Modifier.width(5.dp))
            Text(
                level.label,
                fontSize = 12.sp,
                color = if (onLight) HomeColors.SecondaryDark else HomeColors.Secondary,
                maxLines = 1,
            )
        }
    }
}

// --- Room controls (bottom sheet) ---------------------------------------------

/** Starts a warm-up, or says how far along it is and stops it. */
@Composable
private fun WarmUpRow(
    warmUp: WarmUp?,
    firstF: Int?,
    targetF: Int,
    enabled: Boolean,
    onWarmUp: (Boolean) -> Unit,
) {
    val unit = LocalTempUnit.current
    val target = setTemp(targetF, unit)
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(16.dp))
            .background(HomeColors.TileRaised)
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(
                if (warmUp != null) "Warming up" else "Warm up first",
                fontSize = 17.sp,
                fontWeight = FontWeight.SemiBold,
                color = if (warmUp != null) HomeColors.Heat else HomeColors.Label,
            )
            Text(
                when {
                    warmUp == null -> "${setTemp(firstF ?: targetF, unit)} for half an hour, then slowly down to $target over 2 hours"
                    warmUp.holdsUntil * 1000 > System.currentTimeMillis() ->
                        "Eases down from ${timeOf(warmUp.holdsUntil)}, at $target by ${timeOf(warmUp.endsAt)}"
                    else -> "Easing down to $target by ${timeOf(warmUp.endsAt)}"
                },
                fontSize = 13.sp,
                color = HomeColors.Secondary,
            )
        }
        Spacer(Modifier.width(12.dp))
        if (!enabled) {
            CircularProgressIndicator(modifier = Modifier.size(22.dp), strokeWidth = 2.dp, color = HomeColors.Label)
        } else if (warmUp != null) {
            PillAction("Stop", background = HomeColors.Tile, color = HomeColors.Label) { onWarmUp(false) }
        } else {
            PillAction("Start", background = HomeColors.Heat, color = Color.White) { onWarmUp(true) }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun RoomSheet(
    zone: HouseZone,
    mode: RoomMode,
    targetF: Int,
    bandHalfWidthF: Double,
    minTargetF: Int,
    maxTargetF: Int,
    /** "heat" or "cool": which way the whole house runs. */
    direction: String?,
    /** What a warm-up would heat the room to first; null when there is none to offer. */
    warmUpFirstF: Int?,
    /** A change to the room is on its way. */
    busy: Boolean,
    onWarmUp: (Boolean) -> Unit,
    onMode: (RoomMode) -> Unit,
    onNudge: (Int) -> Unit,
    onResume: () -> Unit,
    onDismiss: () -> Unit,
    history: ZoneHistory? = null,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val hasMonitor = zone.settings.sensorMac != null
    val unit = LocalTempUnit.current
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = HomeColors.Tile,
        contentColor = HomeColors.Label,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 24.dp)
                .navigationBarsPadding()
                .padding(bottom = 16.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text(zone.name, fontSize = 22.sp, fontWeight = FontWeight.Bold)
            Text(roomStatus(zone, mode, targetF, unit), fontSize = 15.sp, color = HomeColors.Secondary)

            Spacer(Modifier.height(24.dp))
            Text(
                roomTemp(zone.temperatureC, unit, precise = true),
                fontSize = 72.sp,
                fontWeight = FontWeight.Thin,
                color = HomeColors.Label,
            )
            Text("in the room", fontSize = 14.sp, color = HomeColors.Secondary)

            Spacer(Modifier.height(28.dp))
            ModeSelector(selected = mode, direction = direction, enabled = zone.connected, onSelect = onMode)

            if (mode != RoomMode.Off) {
                Spacer(Modifier.height(28.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    RoundButton(Icons.Rounded.Remove, "Cooler", enabled = targetF > minTargetF, size = 56.dp) {
                        onNudge(-1)
                    }
                    Column(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        modifier = Modifier.width(140.dp),
                    ) {
                        Text("SET TO", fontSize = 12.sp, letterSpacing = 1.sp, color = HomeColors.Secondary)
                        Text(
                            setTemp(targetF, unit),
                            fontSize = 48.sp,
                            fontWeight = FontWeight.Medium,
                            color = directionColor(direction),
                        )
                    }
                    RoundButton(Icons.Rounded.Add, "Warmer", enabled = targetF < maxTargetF, size = 56.dp) {
                        onNudge(1)
                    }
                }
                Spacer(Modifier.height(10.dp))
                val aimF = zone.warmUp?.targetTempF ?: targetF
                val low = bandTemp(aimF - bandHalfWidthF, unit)
                val high = bandTemp(aimF + bandHalfWidthF, unit)
                val target = setTemp(aimF, unit)
                Text(
                    when {
                        !hasMonitor && direction == "cool" ->
                            "The house is cooling. The heat pump cools this room to $target on its own."
                        !hasMonitor -> "The house is heating. The heat pump keeps this room at $target on its own."
                        direction == "cool" -> "The house is cooling. This room cools above $high and rests at $low."
                        else -> "The house is heating. This room heats below $low and rests at $high."
                    },
                    fontSize = 13.sp,
                    color = HomeColors.Secondary,
                    textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                )
                if (zone.warmUp != null || warmUpFirstF != null) {
                    Spacer(Modifier.height(20.dp))
                    WarmUpRow(zone.warmUp, warmUpFirstF, targetF, enabled = zone.connected && !busy, onWarmUp)
                }
            }

            if (zone.pausedByKumo) {
                val saved = zone.settings.roomMode
                Spacer(Modifier.height(20.dp))
                Notice(
                    "Someone changed this room with its remote or the Kumo app, so it stays that way " +
                        "until you change it here.",
                    HomeColors.Heat,
                )
                TextButton(onClick = { onMode(saved) }) {
                    Text(
                        if (saved == RoomMode.Off) "Turn it off" else "Go back to ${setTemp(zone.settings.targetTempF, unit)}",
                        color = HomeColors.Heat,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
            }
            zone.manualHoldUntil?.let { until ->
                Spacer(Modifier.height(20.dp))
                Notice(
                    "Set from the web page. Back to automatic at ${timeOf(until)}.",
                    HomeColors.Heat,
                )
                TextButton(onClick = onResume) {
                    Text("Resume now", color = HomeColors.Heat, fontWeight = FontWeight.SemiBold)
                }
            }
            if (!zone.connected) {
                Spacer(Modifier.height(20.dp))
                Notice("The indoor unit isn't responding.", HomeColors.Alert)
            }

            // Tapping a reading charts it; tapping it again goes back to temperature.
            var metric by remember(zone.serial) { mutableStateOf(HistoryMetric.Temperature) }
            fun pick(next: HistoryMetric) {
                metric = if (metric == next) HistoryMetric.Temperature else next
            }
            fun charted(next: HistoryMetric) =
                history != null && historyValues(history, next, unit).size >= 2
            zone.reading?.let { reading ->
                Spacer(Modifier.height(24.dp))
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(16.dp))
                        .background(HomeColors.TileRaised)
                        .padding(vertical = 14.dp),
                    horizontalArrangement = Arrangement.SpaceEvenly,
                ) {
                    freshness(reading.co2Ppm)?.let { level ->
                        AirStat(
                            Icons.Rounded.Air,
                            level.label,
                            "${reading.co2Ppm} ppm CO₂",
                            level.color,
                            selected = metric == HistoryMetric.Co2,
                            onClick = if (charted(HistoryMetric.Co2)) ({ pick(HistoryMetric.Co2) }) else null,
                        )
                    }
                    particles(reading.pm25, reading.pm10)?.let { level ->
                        AirStat(
                            Icons.Rounded.Grain,
                            level.label,
                            "PM2.5 ${reading.pm25 ?: "–"} · PM10 ${reading.pm10 ?: "–"}",
                            level.color,
                            selected = metric == HistoryMetric.Dust,
                            onClick = if (charted(HistoryMetric.Dust)) ({ pick(HistoryMetric.Dust) }) else null,
                        )
                    }
                    reading.humidity?.let {
                        AirStat(
                            Icons.Rounded.WaterDrop,
                            "${it.toInt()}%",
                            humidityNote(it) ?: "Humidity",
                            HomeColors.Cool,
                            selected = metric == HistoryMetric.Humidity,
                            onClick = if (charted(HistoryMetric.Humidity)) ({ pick(HistoryMetric.Humidity) }) else null,
                        )
                    }
                }
            }

            if (history != null && charted(metric)) {
                Spacer(Modifier.height(20.dp))
                Box(
                    Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(16.dp))
                        .background(HomeColors.TileRaised)
                        .padding(14.dp),
                ) {
                    HistoryChart(history, unit, metric)
                }
            }
        }
    }
}

@Composable
private fun AirStat(
    icon: ImageVector,
    value: String,
    caption: String,
    tint: Color,
    selected: Boolean = false,
    onClick: (() -> Unit)? = null,
) {
    Column(
        horizontalAlignment = Alignment.CenterHorizontally,
        modifier = Modifier
            .clip(RoundedCornerShape(12.dp))
            .background(if (selected) HomeColors.Tile else Color.Transparent)
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .padding(horizontal = 10.dp, vertical = 6.dp),
    ) {
        Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(20.dp))
        Spacer(Modifier.height(4.dp))
        Text(value, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, color = HomeColors.Label)
        Text(caption, fontSize = 12.sp, color = HomeColors.Secondary)
    }
}

/** Off · Auto · Heat · Cool, as a segmented control. */
@Composable
private fun ModeSelector(selected: RoomMode, direction: String?, enabled: Boolean, onSelect: (RoomMode) -> Unit) {
    // Off or On: whether the room heats or cools is the house's direction.
    SegmentedControl(
        options = listOf(RoomMode.Off, RoomMode.Auto),
        selected = if (selected == RoomMode.Off) RoomMode.Off else RoomMode.Auto,
        label = { it.label },
        color = { if (it == RoomMode.Off) Color(0xFF636366) else directionColor(direction) },
        enabled = { enabled || it == RoomMode.Off },
        onSelect = onSelect,
    )
}

/** An iOS-style segmented control with a sliding thumb. */
@Composable
fun <T> SegmentedControl(
    options: List<T>,
    selected: T,
    label: (T) -> String,
    onSelect: (T) -> Unit,
    color: (T) -> Color = { Color(0xFF636366) },
    enabled: (T) -> Boolean = { true },
) {
    BoxWithConstraints(
        modifier = Modifier
            .fillMaxWidth()
            .height(44.dp)
            .clip(RoundedCornerShape(12.dp))
            .background(HomeColors.TileRaised)
            .padding(3.dp),
    ) {
        val segment = maxWidth / options.size
        val offset by animateDpAsState(segment * options.indexOf(selected).coerceAtLeast(0), label = "thumb")
        val thumb by animateColorAsState(color(selected), label = "thumbColor")
        Box(
            modifier = Modifier
                .offset(x = offset)
                .width(segment)
                .fillMaxHeight()
                .clip(RoundedCornerShape(10.dp))
                .background(thumb),
        )
        Row(Modifier.fillMaxWidth()) {
            options.forEach { option ->
                val isSelected = option == selected
                val allowed = enabled(option)
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxHeight()
                        .clip(RoundedCornerShape(10.dp))
                        .clickable(enabled = allowed && !isSelected) { onSelect(option) },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        label(option),
                        fontSize = 15.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = when {
                            isSelected -> Color.White
                            allowed -> HomeColors.Label
                            else -> HomeColors.Secondary.copy(alpha = 0.5f)
                        },
                    )
                }
            }
        }
    }
}
