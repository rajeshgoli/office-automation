package com.rajesh.home.ui

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Lightbulb
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.rajesh.home.data.HatchSound
import com.rajesh.home.data.NightlightState

/** Bluetooth permissions the nightlight needs on this Android version. */
fun nightlightPermissions(): Array<String> =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        arrayOf(Manifest.permission.BLUETOOTH_SCAN, Manifest.permission.BLUETOOTH_CONNECT)
    } else {
        arrayOf(Manifest.permission.ACCESS_FINE_LOCATION)
    }

fun hasNightlightPermission(context: Context): Boolean =
    nightlightPermissions().all { context.checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED }

private data class LightColor(val name: String, val red: Int, val green: Int, val blue: Int)

private val lightColors = listOf(
    LightColor("Yellow", 255, 180, 0),
    LightColor("Warm", 255, 120, 30),
    LightColor("Red", 255, 0, 0),
    LightColor("Pink", 255, 50, 120),
    LightColor("Purple", 150, 40, 255),
    LightColor("Blue", 0, 90, 255),
    LightColor("Teal", 0, 200, 170),
    LightColor("Green", 30, 220, 40),
)

private fun NightlightState.swatch(): Color = Color(red, green, blue)

private fun NightlightState.colorName(): String =
    lightColors.firstOrNull { it.red == red && it.green == green && it.blue == blue }?.name ?: "Custom colour"

private fun describe(state: NightlightState): String = buildList {
    add(state.colorName())
    add("${state.brightness}%")
    add(if (state.muted) "no sound" else "${HatchSound.of(state.sound).label} ${state.volume}%")
}.joinToString(" · ")

@Composable
fun NightlightTile(ui: NightlightUi, onOpen: () -> Unit) {
    val state = ui.state
    val lit = state?.on == true
    Tile(modifier = Modifier.fillMaxWidth(), onClick = onOpen) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(
                modifier = Modifier
                    .size(38.dp)
                    .clip(CircleShape)
                    .background(if (lit) state!!.swatch() else HomeColors.TileRaised),
                contentAlignment = Alignment.Center,
            ) {
                if (ui.busy) {
                    CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp, color = Color.White)
                } else {
                    Icon(
                        Icons.Rounded.Lightbulb,
                        contentDescription = null,
                        tint = if (lit) Color.White else HomeColors.Secondary,
                        modifier = Modifier.size(21.dp),
                    )
                }
            }
            Spacer(Modifier.width(12.dp))
            Column {
                Text("Nightlight", fontSize = 17.sp, fontWeight = FontWeight.SemiBold, color = HomeColors.Label)
                Text(
                    when {
                        state == null && ui.error != null -> ui.error
                        state == null -> "Tap to connect"
                        !state.on -> "Off"
                        else -> describe(state)
                    },
                    fontSize = 13.sp,
                    color = HomeColors.Secondary,
                )
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NightlightSheet(
    ui: NightlightUi,
    goodnight: NightlightState,
    onChange: (NightlightState) -> Unit,
    onSaveForGoodnight: (NightlightState) -> Unit,
    onRetry: () -> Unit,
    onChoose: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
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
        ) {
            Text("Nightlight", fontSize = 22.sp, fontWeight = FontWeight.Bold)
            Text(
                when {
                    ui.error != null -> ui.error
                    ui.busy && !ui.reached -> "Connecting over Bluetooth…"
                    ui.busy -> "Sending…"
                    else -> "Connected"
                },
                fontSize = 15.sp,
                color = if (ui.error != null) HomeColors.Alert else HomeColors.Secondary,
            )

            val state = ui.state
            if (state == null) {
                Spacer(Modifier.height(24.dp))
                if (ui.busy) {
                    Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                        CircularProgressIndicator(color = HomeColors.Label)
                    }
                } else if (ui.choices.isNotEmpty()) {
                    Text(
                        "Which one is the nightlight? The closest devices are first. This phone remembers your pick.",
                        fontSize = 14.sp,
                        color = HomeColors.Secondary,
                    )
                    Spacer(Modifier.height(12.dp))
                    ui.choices.forEach { device ->
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(androidx.compose.foundation.shape.RoundedCornerShape(14.dp))
                                .clickable { onChoose(device.address) }
                                .padding(vertical = 10.dp, horizontal = 4.dp),
                        ) {
                            Column(Modifier.weight(1f)) {
                                Text(device.name ?: "Unnamed device", fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
                                Text(
                                    when {
                                        device.rssi > -60 -> "Very close"
                                        device.rssi > -80 -> "Nearby"
                                        else -> "Far away"
                                    } + " · " + device.address,
                                    fontSize = 13.sp,
                                    color = HomeColors.Secondary,
                                )
                            }
                        }
                    }
                    Spacer(Modifier.height(12.dp))
                    PillButton("Look again", onRetry)
                } else {
                    Text(
                        "Be near the nightlight with Bluetooth on. If the Hatch app is open, close it first.",
                        fontSize = 14.sp,
                        color = HomeColors.Secondary,
                    )
                    Spacer(Modifier.height(16.dp))
                    PillButton("Try again", onRetry)
                }
                return@Column
            }

            Spacer(Modifier.height(20.dp))
            SegmentedControl(
                options = listOf(false, true),
                selected = state.on,
                label = { if (it) "On" else "Off" },
                onSelect = { onChange(state.copy(on = it)) },
                color = { if (it) state.swatch() else Color(0xFF636366) },
            )

            Spacer(Modifier.height(24.dp))
            Label("Colour")
            Row(
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                modifier = Modifier.horizontalScroll(rememberScrollState()),
            ) {
                lightColors.forEach { color ->
                    val selected = color.red == state.red && color.green == state.green && color.blue == state.blue
                    Box(
                        modifier = Modifier
                            .size(40.dp)
                            .clip(CircleShape)
                            .background(Color(color.red, color.green, color.blue))
                            .border(
                                width = if (selected) 3.dp else 0.dp,
                                color = if (selected) Color.White else Color.Transparent,
                                shape = CircleShape,
                            )
                            .clickable {
                                onChange(state.copy(on = true, red = color.red, green = color.green, blue = color.blue))
                            },
                    )
                }
            }

            Spacer(Modifier.height(24.dp))
            Label("Brightness · ${state.brightness}%")
            Slider(
                value = state.brightness.toFloat(),
                onValueChange = { onChange(state.copy(brightness = it.toInt().coerceAtLeast(1))) },
                valueRange = 1f..100f,
                colors = SliderDefaults.colors(thumbColor = Color.White, activeTrackColor = state.swatch()),
            )

            Spacer(Modifier.height(16.dp))
            Label("Sound")
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                modifier = Modifier.horizontalScroll(rememberScrollState()),
            ) {
                HatchSound.entries.forEach { sound ->
                    val selected = sound.id == state.sound
                    Box(
                        modifier = Modifier
                            .clip(CircleShape)
                            .background(if (selected) HomeColors.TileActive else HomeColors.TileRaised)
                            .clickable {
                                val volume = if (sound != HatchSound.None && state.volume == 0) 30 else state.volume
                                onChange(state.copy(sound = sound.id, volume = volume))
                            }
                            .padding(horizontal = 14.dp, vertical = 8.dp),
                    ) {
                        Text(
                            sound.label,
                            fontSize = 15.sp,
                            color = if (selected) HomeColors.LabelDark else HomeColors.Label,
                        )
                    }
                }
            }

            if (state.sound != HatchSound.None.id) {
                Spacer(Modifier.height(16.dp))
                Label("Volume · ${state.volume}%")
                Slider(
                    value = state.volume.toFloat(),
                    onValueChange = { onChange(state.copy(volume = it.toInt())) },
                    valueRange = 0f..100f,
                    colors = SliderDefaults.colors(thumbColor = Color.White, activeTrackColor = HomeColors.Cool),
                )
            }

            Spacer(Modifier.height(24.dp))
            val savedForGoodnight = goodnight == state.copy(on = true)
            PillButton(
                if (savedForGoodnight) "Goodnight uses this" else "Use this for Goodnight",
                enabled = !savedForGoodnight && state.on,
            ) { onSaveForGoodnight(state) }
            Spacer(Modifier.height(6.dp))
            Text(
                "Goodnight turns the nightlight on: ${describe(goodnight)}.",
                fontSize = 13.sp,
                color = HomeColors.Secondary,
            )
        }
    }
}

@Composable
private fun Label(text: String) {
    Text(
        text,
        fontSize = 13.sp,
        color = HomeColors.Secondary,
        modifier = Modifier.padding(bottom = 8.dp),
    )
}

@Composable
private fun PillButton(label: String, onClick: () -> Unit) = PillButton(label, enabled = true, onClick = onClick)

@Composable
private fun PillButton(label: String, enabled: Boolean, onClick: () -> Unit) {
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(44.dp)
            .clip(CircleShape)
            .background(if (enabled) HomeColors.TileActive else HomeColors.TileRaised)
            .clickable(enabled = enabled, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            label,
            fontSize = 16.sp,
            fontWeight = FontWeight.SemiBold,
            color = if (enabled) HomeColors.LabelDark else HomeColors.Secondary,
        )
    }
}
