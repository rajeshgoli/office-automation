package com.rajesh.home.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.rajesh.home.data.HouseGarage
import java.text.NumberFormat
import kotlin.math.abs
import kotlin.math.roundToInt

/** One garage command: [action] with its [position] or [on], and whether the user confirmed it. */
data class GarageCommand(
    val action: String,
    val position: Int? = null,
    val on: Boolean? = null,
    val confirm: Boolean = false,
)

private val Beam = Color(0xFF30D158)

/** Quick stops on the way up: a gap for air, half, all the way. */
private val Presets = listOf("Closed" to 0, "Vent" to 10, "Half" to 50, "Open" to 100)

private fun stateLabel(garage: HouseGarage): String = when {
    !garage.online -> "Not responding"
    garage.state == "open" -> if ((garage.position ?: 100) in 1..99) "Open ${garage.position}%" else "Open"
    garage.state == "closed" -> "Closed"
    garage.state == "opening" -> "Opening…"
    garage.state == "closing" -> "Closing…"
    garage.state == "stopped" -> garage.position?.let { "Stopped, $it% open" } ?: "Stopped"
    else -> "Checking…"
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun GarageSheet(
    garage: HouseGarage,
    busy: Boolean,
    onCommand: (GarageCommand) -> Unit,
    onDismiss: () -> Unit,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val current = garage.position ?: if (garage.state == "closed") 0 else null
    var target by remember { mutableFloatStateOf((current ?: 0).toFloat()) }
    // Follow the door while nobody is dragging the slider.
    var dragging by remember { mutableStateOf(false) }
    LaunchedEffect(current) { if (!dragging && current != null) target = current.toFloat() }
    var confirm by remember { mutableStateOf<GarageCommand?>(null) }
    val moving = garage.state == "opening" || garage.state == "closing"
    val canCommand = garage.online && !busy

    /**
     * Asks first for anything that brings the door down; only an answered
     * dialog marks a command confirmed. If the door has moved up since this
     * phone looked, the server asks for the confirmation instead.
     */
    fun send(command: GarageCommand, lowers: Boolean) {
        if (lowers) confirm = command else onCommand(command)
    }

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
                .padding(bottom = 24.dp),
        ) {
            Text(garage.name, fontSize = 22.sp, fontWeight = FontWeight.Bold)
            val since = garage.stateChangedAt?.takeIf { !moving && garage.online }?.let { " since ${timeOf(it)}" }.orEmpty()
            Text(
                if (busy) "Sending…" else stateLabel(garage) + since,
                fontSize = 15.sp,
                color = HomeColors.Secondary,
            )
            if (garage.online && garage.obstruction == true) {
                Text("Something is in the door's way", fontSize = 14.sp, color = HomeColors.Alert)
            }

            Spacer(Modifier.height(18.dp))
            GarageDoorPicture(garage)
            Spacer(Modifier.height(18.dp))

            // Big main action, like the opener's own button.
            val (label, color) = when {
                moving -> "Stop" to HomeColors.Alert
                garage.state == "closed" -> "Open" to HomeColors.Unlocked
                else -> "Close" to HomeColors.Locked
            }
            // Stop and open never wait on a command still sending.
            val mainEnabled = if (label == "Close") canCommand else garage.online
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(14.dp))
                    .background(if (mainEnabled) color else HomeColors.TileRaised)
                    .clickable(enabled = mainEnabled) {
                        when (label) {
                            "Stop" -> onCommand(GarageCommand("stop"))
                            "Open" -> onCommand(GarageCommand("open"))
                            else -> send(GarageCommand("close"), lowers = true)
                        }
                    }
                    .padding(vertical = 14.dp),
                horizontalArrangement = Arrangement.Center,
            ) {
                Text(label, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, color = Color.White)
            }
            if (garage.state == "closing") {
                // Reverse straight away, without stopping first.
                Spacer(Modifier.height(10.dp))
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(14.dp))
                        .background(if (garage.online) HomeColors.Unlocked else HomeColors.TileRaised)
                        .clickable(enabled = garage.online) { onCommand(GarageCommand("open")) }
                        .padding(vertical = 14.dp),
                    horizontalArrangement = Arrangement.Center,
                ) {
                    Text("Open instead", fontSize = 17.sp, fontWeight = FontWeight.SemiBold, color = Color.White)
                }
            }

            Spacer(Modifier.height(22.dp))
            Text("Open part way", fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
            Row(
                modifier = Modifier.fillMaxWidth().padding(top = 10.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Presets.forEach { (name, percent) ->
                    val selected = !moving && current == percent
                    Text(
                        name,
                        modifier = Modifier
                            .weight(1f)
                            .clip(RoundedCornerShape(50))
                            .background(if (selected) HomeColors.TileActive else HomeColors.TileRaised)
                            .clickable(enabled = canCommand && !selected) {
                                target = percent.toFloat()
                                send(
                                    GarageCommand("position", position = percent),
                                    lowers = current == null || percent < current,
                                )
                            }
                            .padding(vertical = 9.dp),
                        fontSize = 14.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = if (selected) HomeColors.LabelDark else HomeColors.Label,
                        textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                    )
                }
            }
            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(top = 6.dp)) {
                Slider(
                    value = target,
                    onValueChange = {
                        dragging = true
                        target = it
                    },
                    onValueChangeFinished = { dragging = false },
                    valueRange = 0f..100f,
                    enabled = canCommand,
                    modifier = Modifier.weight(1f),
                    colors = SliderDefaults.colors(
                        thumbColor = Color.White,
                        activeTrackColor = HomeColors.Unlocked,
                        inactiveTrackColor = HomeColors.TileRaised,
                    ),
                )
                Spacer(Modifier.width(12.dp))
                val percent = target.roundToInt()
                val changed = current == null || abs(percent - current) >= 2
                Text(
                    if (changed) "Go to $percent%" else "$percent%",
                    modifier = Modifier
                        .clip(RoundedCornerShape(50))
                        .background(if (changed && canCommand) HomeColors.Unlocked else HomeColors.TileRaised)
                        .clickable(enabled = changed && canCommand) {
                            send(
                                GarageCommand("position", position = percent),
                                lowers = current == null || percent < current,
                            )
                        }
                        .padding(horizontal = 14.dp, vertical = 8.dp),
                    fontSize = 14.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = Color.White,
                )
            }

            Spacer(Modifier.height(14.dp))
            SwitchRow(
                title = "Light",
                subtitle = "The opener's own light",
                checked = garage.light == true,
                enabled = canCommand && garage.light != null,
                accent = HomeColors.Unlocked,
            ) { onCommand(GarageCommand("light", on = it)) }
            SwitchRow(
                title = "Lock out remotes",
                subtitle = "Car buttons and the keypad stop working. The wall button and this app still work.",
                checked = garage.remotesLocked == true,
                enabled = canCommand && garage.remotesLocked != null,
                accent = HomeColors.Locked,
            ) { onCommand(GarageCommand("lock_remotes", on = it)) }

            Spacer(Modifier.height(14.dp))
            val details = buildList {
                add("Safety beam" to if (garage.obstruction == true) "Blocked" else if (garage.obstruction == false) "Clear" else "—")
                if (garage.motion == true) add("Motion" to "Someone's in the garage")
                garage.openings?.let { add("Opened" to "${NumberFormat.getIntegerInstance().format(it)} times") }
                val open = garage.openingSeconds?.roundToInt()
                val close = garage.closingSeconds?.roundToInt()
                if (open != null && close != null) add("Travel" to "$open s up, $close s down")
            }
            details.forEach { (name, value) ->
                Row(Modifier.fillMaxWidth().padding(vertical = 5.dp)) {
                    Text(name, fontSize = 15.sp, color = HomeColors.Secondary, modifier = Modifier.weight(1f))
                    Text(
                        value,
                        fontSize = 15.sp,
                        color = if (name == "Safety beam" && garage.obstruction == true) HomeColors.Alert else HomeColors.Label,
                    )
                }
            }
        }
    }

    confirm?.let { command ->
        GarageConfirmDialog(
            garage = garage,
            command = command,
            onConfirm = {
                confirm = null
                onCommand(command.copy(confirm = true))
            },
            onDismiss = {
                confirm = null
                current?.let { target = it.toFloat() }
            },
        )
    }
}

/** Asks before [command] brings the door down. */
@Composable
fun GarageConfirmDialog(
    garage: HouseGarage,
    command: GarageCommand,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
) {
    val where = when {
        command.action == "close" || command.position == 0 -> "Close the ${garage.name.lowercase()}?"
        else -> "Lower the ${garage.name.lowercase()} to ${command.position}%?"
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = HomeColors.TileRaised,
        title = { Text(where, color = HomeColors.Label) },
        text = {
            Text(
                "Make sure nothing is under the door. The opener still stops if its safety sensors see something.",
                color = HomeColors.Secondary,
            )
        },
        confirmButton = {
            TextButton(onClick = onConfirm) {
                Text("Lower it", color = HomeColors.Locked, fontWeight = FontWeight.SemiBold)
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("Cancel", color = HomeColors.Label) }
        },
    )
}

@Composable
private fun SwitchRow(
    title: String,
    subtitle: String,
    checked: Boolean,
    enabled: Boolean,
    accent: Color,
    onChange: (Boolean) -> Unit,
) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(title, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
            Text(subtitle, fontSize = 13.sp, color = HomeColors.Secondary)
        }
        Spacer(Modifier.width(12.dp))
        Switch(
            checked = checked,
            enabled = enabled,
            onCheckedChange = onChange,
            colors = SwitchDefaults.colors(
                checkedThumbColor = Color.White,
                checkedTrackColor = accent,
                uncheckedThumbColor = Color.White,
                uncheckedTrackColor = HomeColors.TileRaised,
                uncheckedBorderColor = Color.Transparent,
            ),
        )
    }
}

/**
 * The door drawn in its frame. While it moves the picture runs at the speed
 * the board measured, so it rolls up or down like the real one between the
 * app's updates; the safety beam glows across the bottom, red when blocked.
 */
@Composable
private fun GarageDoorPicture(garage: HouseGarage) {
    val reported = (garage.position ?: if (garage.state == "closed") 0 else 100).coerceIn(0, 100)
    val shown = remember { Animatable(reported / 100f) }
    LaunchedEffect(garage.state, reported) {
        val goal = when (garage.state) {
            "opening" -> 1f
            "closing" -> 0f
            else -> reported / 100f
        }
        shown.snapTo(reported / 100f)
        val seconds = when (garage.state) {
            "opening" -> garage.openingSeconds ?: 13.0
            "closing" -> garage.closingSeconds ?: 13.0
            else -> 0.6
        }
        val millis = (abs(goal - shown.value) * seconds * 1000).toInt().coerceAtLeast(1)
        shown.animateTo(goal, tween(millis, easing = LinearEasing))
    }
    val lightOn = garage.light == true
    val blocked = garage.obstruction == true

    Canvas(
        modifier = Modifier
            .fillMaxWidth()
            .height(170.dp),
    ) {
        val frame = 10.dp.toPx()
        val openingLeft = size.width * 0.12f
        val openingWidth = size.width * 0.76f
        val top = 18.dp.toPx()
        val openingHeight = size.height - top - 6.dp.toPx()
        // Header and posts.
        drawRoundRect(
            color = Color(0xFF3A3A3C),
            topLeft = Offset(openingLeft - frame, top - frame),
            size = Size(openingWidth + frame * 2, openingHeight + frame),
            cornerRadius = CornerRadius(6.dp.toPx()),
        )
        // The garage inside: dark, lit warm when the light is on.
        drawRect(
            brush = if (lightOn) {
                Brush.verticalGradient(listOf(Color(0xFF6B5A2E), Color(0xFF241F14)), startY = top, endY = top + openingHeight)
            } else {
                Brush.verticalGradient(listOf(Color(0xFF1C1C1E), Color(0xFF0E0E10)), startY = top, endY = top + openingHeight)
            },
            topLeft = Offset(openingLeft, top),
            size = Size(openingWidth, openingHeight),
        )
        // The door: what's left of it hangs from the header.
        val doorHeight = openingHeight * (1f - shown.value)
        clipRect(openingLeft, top, openingLeft + openingWidth, top + openingHeight) {
            val panels = 4
            val panelHeight = openingHeight / panels
            for (index in 0 until panels) {
                // Panels roll up: the bottom panel's bottom edge is the door's.
                val panelBottom = top + doorHeight - index * panelHeight
                val panelTop = panelBottom - panelHeight
                if (panelBottom <= top) continue
                drawRect(
                    color = Color(0xFFD1D1D6),
                    topLeft = Offset(openingLeft, panelTop),
                    size = Size(openingWidth, panelHeight),
                )
                drawLine(
                    color = Color(0xFF8E8E93),
                    start = Offset(openingLeft, panelTop),
                    end = Offset(openingLeft + openingWidth, panelTop),
                    strokeWidth = 2.dp.toPx(),
                )
                // Raised panels across each section.
                val inset = 8.dp.toPx()
                val cells = 4
                val cellWidth = (openingWidth - inset * (cells + 1)) / cells
                for (cell in 0 until cells) {
                    drawRoundRect(
                        color = Color(0xFFB8B8BE),
                        topLeft = Offset(openingLeft + inset + cell * (cellWidth + inset), panelTop + inset),
                        size = Size(cellWidth, panelHeight - inset * 2),
                        cornerRadius = CornerRadius(3.dp.toPx()),
                    )
                }
            }
        }
        // Safety beam across the bottom of the opening.
        val beamY = top + openingHeight - 6.dp.toPx()
        if (garage.obstruction != null) {
            drawLine(
                color = if (blocked) HomeColors.Alert else Beam.copy(alpha = 0.7f),
                start = Offset(openingLeft, beamY),
                end = Offset(openingLeft + openingWidth, beamY),
                strokeWidth = 2.dp.toPx(),
                pathEffect = if (blocked) null else PathEffect.dashPathEffect(floatArrayOf(10f, 8f)),
            )
            listOf(openingLeft, openingLeft + openingWidth).forEach { x ->
                drawCircle(color = if (blocked) HomeColors.Alert else Beam, radius = 4.dp.toPx(), center = Offset(x, beamY))
            }
        }
    }
}
