package com.rajesh.home.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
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
import androidx.compose.material.icons.rounded.LocalFireDepartment
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material.icons.rounded.LockOpen
import androidx.compose.material.icons.rounded.PowerSettingsNew
import androidx.compose.material.icons.rounded.Remove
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
import com.rajesh.home.data.HouseLock
import com.rajesh.home.data.HouseZone
import com.rajesh.home.data.RoomMode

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
private fun RoundButton(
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

// --- Front door ----------------------------------------------------------------

@Composable
fun LockTile(lock: HouseLock, busy: Boolean, onCommand: (unlock: Boolean) -> Unit) {
    var confirmUnlock by remember { mutableStateOf(false) }
    val locked = lock.locked
    val name = lock.name ?: "Front Door"
    val lowBattery = lock.batteryPercent != null && lock.batteryPercent <= 25
    val status = when {
        busy -> if (locked == true) "Unlocking…" else "Locking…"
        locked == true -> "Locked"
        locked == false -> "Unlocked"
        lock.online == false -> "Not responding"
        else -> "Checking…"
    }
    val since = lock.stateChangedAt?.takeIf { locked != null && !busy }?.let { " since ${timeOf(it)}" }.orEmpty()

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
            if (busy) {
                CircularProgressIndicator(
                    modifier = Modifier.size(22.dp),
                    strokeWidth = 2.dp,
                    color = if (onLight) HomeColors.LabelDark else HomeColors.Label,
                )
            } else if (locked == true && lock.allowUnlock) {
                PillAction("Unlock", background = HomeColors.TileRaised, color = HomeColors.Label) {
                    confirmUnlock = true
                }
            } else if (locked == false) {
                PillAction("Lock", background = HomeColors.Locked, color = Color.White) { onCommand(false) }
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
    mode == RoomMode.Heat -> Icons.Rounded.LocalFireDepartment
    mode == RoomMode.Cool -> Icons.Rounded.AcUnit
    mode == RoomMode.Auto -> Icons.Rounded.Thermostat
    else -> Icons.Rounded.PowerSettingsNew
}

/** Running rooms get a light tile, like a light that's on. */
private fun isRunning(zone: HouseZone): Boolean =
    zone.activity == "heating" || zone.activity == "cooling"

@Composable
private fun RoomBadge(zone: HouseZone, mode: RoomMode, size: Dp = 38.dp) {
    val running = isRunning(zone)
    val accent = when {
        zone.activity == "cooling" -> HomeColors.Cool
        zone.activity == "heating" -> HomeColors.Heat
        else -> modeColor(mode)
    }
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

/** A room in the grid: tap for its controls. */
@Composable
fun RoomTile(zone: HouseZone, mode: RoomMode, targetF: Int, onOpen: () -> Unit) {
    val running = isRunning(zone)
    Tile(
        modifier = Modifier
            .fillMaxWidth()
            .height(132.dp),
        color = if (running) HomeColors.TileActive else HomeColors.Tile,
        onClick = onOpen,
    ) {
        Column(Modifier.fillMaxHeight()) {
            Row(verticalAlignment = Alignment.Top) {
                RoomBadge(zone, mode)
                Spacer(Modifier.weight(1f))
                Text(
                    wholeF(zone.temperatureC),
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
                roomStatus(zone, mode, targetF),
                fontSize = 13.sp,
                color = if (running) HomeColors.SecondaryDark else HomeColors.Secondary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/** The room used most: a full-width tile with its set temperature right on it. */
@Composable
fun FeaturedRoomTile(
    zone: HouseZone,
    mode: RoomMode,
    targetF: Int,
    canAdjust: Boolean,
    onNudge: (Int) -> Unit,
    onOpen: () -> Unit,
) {
    val running = isRunning(zone)
    val label = if (running) HomeColors.LabelDark else HomeColors.Label
    val secondary = if (running) HomeColors.SecondaryDark else HomeColors.Secondary
    Tile(
        modifier = Modifier.fillMaxWidth(),
        color = if (running) HomeColors.TileActive else HomeColors.Tile,
        onClick = onOpen,
    ) {
        Column {
            Row(verticalAlignment = Alignment.CenterVertically) {
                RoomBadge(zone, mode, size = 44.dp)
                Spacer(Modifier.width(14.dp))
                Column(Modifier.weight(1f)) {
                    Text(zone.name, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, color = label)
                    Text(roomStatus(zone, mode, targetF), fontSize = 14.sp, color = secondary)
                }
                Text(wholeF(zone.temperatureC), fontSize = 40.sp, fontWeight = FontWeight.Light, color = label)
            }
            if (mode != RoomMode.Off) {
                Spacer(Modifier.height(14.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("Set to", fontSize = 15.sp, color = secondary, modifier = Modifier.weight(1f))
                    RoundButton(
                        Icons.Rounded.Remove,
                        "Cooler",
                        enabled = canAdjust,
                        background = if (running) Color(0xFFE5E5EA) else HomeColors.TileRaised,
                        tint = label,
                    ) { onNudge(-1) }
                    Text(
                        "$targetF°",
                        fontSize = 26.sp,
                        fontWeight = FontWeight.Medium,
                        color = label,
                        modifier = Modifier.width(72.dp),
                        textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                    )
                    RoundButton(
                        Icons.Rounded.Add,
                        "Warmer",
                        enabled = canAdjust,
                        background = if (running) Color(0xFFE5E5EA) else HomeColors.TileRaised,
                        tint = label,
                    ) { onNudge(1) }
                }
            }
        }
    }
}

// --- Room controls (bottom sheet) ---------------------------------------------

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun RoomSheet(
    zone: HouseZone,
    mode: RoomMode,
    targetF: Int,
    bandHalfWidthF: Double,
    minTargetF: Int,
    maxTargetF: Int,
    onMode: (RoomMode) -> Unit,
    onNudge: (Int) -> Unit,
    onResume: () -> Unit,
    onDismiss: () -> Unit,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val hasMonitor = zone.settings.sensorMac != null
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = HomeColors.Tile,
        contentColor = HomeColors.Label,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 24.dp)
                .navigationBarsPadding()
                .padding(bottom = 16.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text(zone.name, fontSize = 22.sp, fontWeight = FontWeight.Bold)
            Text(roomStatus(zone, mode, targetF), fontSize = 15.sp, color = HomeColors.Secondary)

            Spacer(Modifier.height(24.dp))
            Text(
                preciseF(zone.temperatureC),
                fontSize = 72.sp,
                fontWeight = FontWeight.Thin,
                color = HomeColors.Label,
            )
            Text("in the room", fontSize = 14.sp, color = HomeColors.Secondary)

            Spacer(Modifier.height(28.dp))
            ModeSelector(selected = mode, enabled = zone.connected, onSelect = onMode)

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
                        Text("$targetF°", fontSize = 48.sp, fontWeight = FontWeight.Medium, color = modeColor(mode))
                    }
                    RoundButton(Icons.Rounded.Add, "Warmer", enabled = targetF < maxTargetF, size = 56.dp) {
                        onNudge(1)
                    }
                }
                Spacer(Modifier.height(10.dp))
                val low = "%.1f°".format(targetF - bandHalfWidthF)
                val high = "%.1f°".format(targetF + bandHalfWidthF)
                Text(
                    when {
                        !hasMonitor && mode == RoomMode.Auto ->
                            "The heat pump heats or cools to stay near $targetF°"
                        !hasMonitor -> "The heat pump holds $targetF° on its own"
                        mode == RoomMode.Auto -> "Heats below $low and cools above $high"
                        mode == RoomMode.Heat -> "Heats when it drops to $low and rests at $high"
                        else -> "Cools when it climbs to $high and rests at $low"
                    },
                    fontSize = 13.sp,
                    color = HomeColors.Secondary,
                    textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                )
            }

            zone.manualHoldUntil?.let { until ->
                Spacer(Modifier.height(20.dp))
                Notice(
                    "Paused after a change in the Kumo app, until ${timeOf(until)}.",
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
                    reading.humidity?.let {
                        AirStat(Icons.Rounded.WaterDrop, "${it.toInt()}%", "Humidity", HomeColors.Cool)
                    }
                    airQuality(reading.co2Ppm)?.let { (label, color) ->
                        AirStat(Icons.Rounded.Air, label, "${reading.co2Ppm} ppm CO₂", color)
                    }
                }
            }
        }
    }
}

@Composable
private fun AirStat(icon: ImageVector, value: String, caption: String, tint: Color) {
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(20.dp))
        Spacer(Modifier.height(4.dp))
        Text(value, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, color = HomeColors.Label)
        Text(caption, fontSize = 12.sp, color = HomeColors.Secondary)
    }
}

/** An iOS-style segmented control: Off · Heat · Cool. */
@Composable
private fun ModeSelector(selected: RoomMode, enabled: Boolean, onSelect: (RoomMode) -> Unit) {
    val modes = RoomMode.entries
    BoxWithConstraints(
        modifier = Modifier
            .fillMaxWidth()
            .height(44.dp)
            .clip(RoundedCornerShape(12.dp))
            .background(HomeColors.TileRaised)
            .padding(3.dp),
    ) {
        val segment = maxWidth / modes.size
        val offset by animateDpAsState(segment * modes.indexOf(selected), label = "thumb")
        val thumb by animateColorAsState(
            if (selected == RoomMode.Off) Color(0xFF636366) else modeColor(selected),
            label = "thumbColor",
        )
        Box(
            modifier = Modifier
                .offset(x = offset)
                .width(segment)
                .fillMaxHeight()
                .clip(RoundedCornerShape(10.dp))
                .background(thumb),
        )
        Row(Modifier.fillMaxWidth()) {
            modes.forEach { mode ->
                val isSelected = mode == selected
                val allowed = enabled || mode == RoomMode.Off
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxHeight()
                        .clip(RoundedCornerShape(10.dp))
                        .clickable(enabled = allowed && !isSelected) { onSelect(mode) },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        mode.label,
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
