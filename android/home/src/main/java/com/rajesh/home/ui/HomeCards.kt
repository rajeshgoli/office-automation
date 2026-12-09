package com.rajesh.home.ui

import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CheckboxDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.rajesh.home.data.HouseAction
import com.rajesh.home.data.HouseLock
import com.rajesh.home.data.HouseSensor
import com.rajesh.home.data.HouseZone
import com.rajesh.oa.core.ui.theme.Amber
import com.rajesh.oa.core.ui.theme.Blue
import com.rajesh.oa.core.ui.theme.Border
import com.rajesh.oa.core.ui.theme.Emerald
import com.rajesh.oa.core.ui.theme.Orange
import com.rajesh.oa.core.ui.theme.Red
import com.rajesh.oa.core.ui.theme.Surface as SurfaceColor
import com.rajesh.oa.core.ui.theme.TextPrimary
import com.rajesh.oa.core.ui.theme.TextSecondary
import kotlinx.coroutines.delay
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

private val CardShape = RoundedCornerShape(24.dp)
private val ButtonShape = RoundedCornerShape(10.dp)
private val Violet = Color(0xFFA78BFA)
private val MODES = listOf("off", "heat", "cool", "auto")
private const val UNLOCK_CONFIRM_MS = 5_000L

@Composable
fun HomeCard(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    Surface(
        modifier = modifier
            .fillMaxWidth()
            .border(1.dp, Border, CardShape),
        shape = CardShape,
        color = SurfaceColor.copy(alpha = 0.5f),
        contentColor = TextPrimary,
    ) {
        Column(Modifier.padding(18.dp)) { content() }
    }
}

@Composable
fun SectionLabel(text: String) {
    Text(
        text = text.uppercase(),
        style = MaterialTheme.typography.labelSmall,
        color = TextSecondary,
        letterSpacing = 1.5.sp,
    )
}

@Composable
fun Notice(text: String, color: Color, onDismiss: (() -> Unit)? = null) {
    Surface(
        modifier = Modifier
            .fillMaxWidth()
            .border(1.dp, color.copy(alpha = 0.45f), RoundedCornerShape(16.dp)),
        shape = RoundedCornerShape(16.dp),
        color = color.copy(alpha = 0.10f),
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(text, style = MaterialTheme.typography.bodySmall, color = color, modifier = Modifier.weight(1f))
            if (onDismiss != null) {
                TextButton(onClick = onDismiss) { Text("OK", color = color) }
            }
        }
    }
}

@Composable
private fun PillButton(
    label: String,
    selected: Boolean = false,
    enabled: Boolean = true,
    selectedColor: Color = TextPrimary,
    selectedTextColor: Color = Color.Black,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    Button(
        onClick = onClick,
        enabled = enabled,
        modifier = modifier.height(40.dp),
        shape = ButtonShape,
        contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 10.dp),
        colors = ButtonDefaults.buttonColors(
            containerColor = if (selected) selectedColor else Border,
            contentColor = if (selected) selectedTextColor else TextPrimary.copy(alpha = 0.8f),
            disabledContainerColor = (if (selected) selectedColor else Border).copy(alpha = 0.4f),
            disabledContentColor = TextSecondary,
        ),
    ) {
        Text(label.uppercase(), fontWeight = FontWeight.Black, fontSize = 12.sp, maxLines = 1)
    }
}

// --- Front door ------------------------------------------------------------

@Composable
fun LockCard(lock: HouseLock, busy: Boolean, onCommand: (unlock: Boolean) -> Unit) {
    var confirmUnlock by remember { mutableStateOf(false) }
    LaunchedEffect(confirmUnlock) {
        if (confirmUnlock) {
            delay(UNLOCK_CONFIRM_MS)
            confirmUnlock = false
        }
    }

    val known = lock.locked != null
    val stateLabel = when (lock.locked) {
        null -> "Unknown"
        true -> "Locked"
        false -> "Unlocked"
    }
    val stateColor = when (lock.locked) {
        null -> TextSecondary
        true -> Emerald
        false -> Amber
    }
    val lowBattery = lock.batteryPercent != null && lock.batteryPercent <= 25

    HomeCard {
        Row(verticalAlignment = Alignment.Top) {
            Column(Modifier.weight(1f)) {
                SectionLabel(lock.name ?: "Front door")
                Spacer(Modifier.height(4.dp))
                Text(stateLabel, fontSize = 36.sp, fontWeight = FontWeight.Black, color = stateColor)
                val detail = buildList {
                    lock.stateChangedAt?.let { add("since ${timeOf(it)}") }
                    if (lock.online == false) add("lock offline")
                    lock.updatedAt?.let { add("checked ${ago(it)}") }
                }.joinToString(" · ")
                if (detail.isNotEmpty()) {
                    Text(detail, style = MaterialTheme.typography.bodySmall, color = TextSecondary)
                }
            }
            lock.batteryPercent?.let { battery ->
                Text(
                    text = "Battery $battery%" + if (lowBattery) " · replace soon" else "",
                    style = MaterialTheme.typography.bodySmall,
                    fontWeight = FontWeight.Bold,
                    color = if (lowBattery) Red else TextSecondary,
                )
            }
        }
        lock.error?.let {
            Spacer(Modifier.height(8.dp))
            Text("Philips: $it", style = MaterialTheme.typography.bodySmall, color = Amber)
        }
        Spacer(Modifier.height(14.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            PillButton(
                label = "Lock",
                enabled = !busy && lock.locked != true,
                modifier = Modifier.weight(1f),
            ) {
                confirmUnlock = false
                onCommand(false)
            }
            if (lock.allowUnlock) {
                PillButton(
                    label = if (confirmUnlock) "Tap again to unlock" else "Unlock",
                    selected = confirmUnlock,
                    selectedColor = Amber,
                    enabled = !busy && lock.locked != false,
                    modifier = Modifier.weight(1f),
                ) {
                    if (confirmUnlock) {
                        confirmUnlock = false
                        onCommand(true)
                    } else {
                        confirmUnlock = true
                    }
                }
            }
        }
        if (busy) {
            Spacer(Modifier.height(10.dp))
            Row(verticalAlignment = Alignment.CenterVertically) {
                CircularProgressIndicator(Modifier.size(14.dp), strokeWidth = 2.dp, color = Emerald)
                Spacer(Modifier.width(8.dp))
                Text("Talking to the lock…", style = MaterialTheme.typography.bodySmall, color = TextSecondary)
            }
        }
        if (!known && !busy) {
            Spacer(Modifier.height(6.dp))
            Text(
                "State unknown until the next check.",
                style = MaterialTheme.typography.bodySmall,
                color = TextSecondary,
            )
        }
    }
}

// --- Zones -----------------------------------------------------------------

private fun modeColor(mode: String): Color = when (mode) {
    "heat" -> Orange
    "cool" -> Blue
    "auto" -> Violet
    else -> TextSecondary
}

@Composable
fun ZoneCard(
    zone: HouseZone,
    sensors: List<HouseSensor>,
    busy: Boolean,
    controlEnabled: Boolean,
    onMode: (mode: String, setpointC: Double?) -> Unit,
    onSettings: (JsonObject) -> Unit,
    onResume: () -> Unit,
) {
    var showBands by remember { mutableStateOf(false) }
    var pickerOpen by remember { mutableStateOf(false) }
    val settings = zone.settings
    val reading = zone.sensor?.reading
    val activeSetpoint = zone.activeSetpointC
    val heldUntil = zone.manualHoldUntil
    fun set(key: String, value: Any) = onSettings(
        JsonObject(
            mapOf(
                key to when (value) {
                    is Boolean -> JsonPrimitive(value)
                    is Number -> JsonPrimitive(value)
                    else -> JsonPrimitive(value.toString())
                },
            ),
        ),
    )

    HomeCard {
        Row(verticalAlignment = Alignment.Top) {
            Column(Modifier.weight(1f)) {
                Text(
                    zone.name.uppercase(),
                    fontWeight = FontWeight.Bold,
                    fontSize = 14.sp,
                    color = TextPrimary.copy(alpha = 0.85f),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = buildString {
                        append(if (zone.connected) "Unit reads ${formatF(zone.roomTempC, 0)}F" else "Unit offline")
                        if (activeSetpoint != null) append(" · set ${formatF(activeSetpoint, 0)}F")
                    },
                    style = MaterialTheme.typography.bodySmall,
                    color = TextSecondary,
                )
            }
            val color = modeColor(zone.mode)
            Surface(
                shape = RoundedCornerShape(50),
                color = color.copy(alpha = 0.12f),
                modifier = Modifier.border(1.dp, color.copy(alpha = 0.35f), RoundedCornerShape(50)),
            ) {
                Text(
                    zone.mode.uppercase(),
                    color = color,
                    fontSize = 10.sp,
                    fontWeight = FontWeight.Black,
                    modifier = Modifier.padding(horizontal = 8.dp, vertical = 3.dp),
                )
            }
        }

        Spacer(Modifier.height(10.dp))
        Row(verticalAlignment = Alignment.Bottom) {
            Column(Modifier.weight(1f)) {
                Row(verticalAlignment = Alignment.Bottom) {
                    Text(
                        formatF(reading?.tempC),
                        fontSize = 44.sp,
                        fontWeight = FontWeight.Black,
                        color = TextPrimary,
                    )
                    if (reading?.tempC != null) {
                        Text("F", fontSize = 18.sp, color = TextSecondary, modifier = Modifier.padding(bottom = 6.dp))
                    }
                }
                Text(
                    text = zone.sensor?.let { sensor ->
                        sensor.name + when {
                            sensor.stale -> " · offline"
                            reading != null -> " · ${ago(reading.receivedAt)}"
                            else -> ""
                        }
                    } ?: "No monitor paired",
                    style = MaterialTheme.typography.bodySmall,
                    color = TextSecondary,
                )
            }
            if (reading != null) {
                Column(horizontalAlignment = Alignment.End) {
                    Text(
                        "${reading.co2Ppm ?: "—"} ppm",
                        fontWeight = FontWeight.Bold,
                        fontSize = 12.sp,
                        color = co2Color(reading.co2Ppm),
                    )
                    Text("${reading.humidity?.let { "%.0f".format(it) } ?: "—"}% RH", fontSize = 12.sp, color = TextSecondary)
                    Text("PM2.5 ${reading.pm25 ?: "—"}", fontSize = 12.sp, color = TextSecondary)
                }
            }
        }

        Spacer(Modifier.height(12.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            MODES.forEach { mode ->
                PillButton(
                    label = mode,
                    selected = zone.mode == mode,
                    enabled = !busy && zone.connected,
                    modifier = Modifier.weight(1f),
                ) { onMode(mode, null) }
            }
        }

        if (activeSetpoint != null) {
            Spacer(Modifier.height(10.dp))
            Row(verticalAlignment = Alignment.CenterVertically) {
                SectionLabel("Unit setpoint")
                Spacer(Modifier.weight(1f))
                Stepper(
                    value = "${formatF(activeSetpoint)}F",
                    enabled = !busy,
                    onDown = { onMode(zone.mode, activeSetpoint - 0.5) },
                    onUp = { onMode(zone.mode, activeSetpoint + 0.5) },
                )
            }
        }

        Spacer(Modifier.height(12.dp))
        Surface(
            shape = RoundedCornerShape(16.dp),
            color = Color.Black.copy(alpha = 0.2f),
            modifier = Modifier
                .fillMaxWidth()
                .border(1.dp, Border, RoundedCornerShape(16.dp)),
        ) {
            Column(Modifier.padding(12.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f)) {
                        val paired = sensors.firstOrNull { it.mac == settings.sensorMac }
                        TextButton(onClick = { pickerOpen = true }, enabled = !busy) {
                            Text(
                                paired?.name ?: "No monitor",
                                color = TextPrimary.copy(alpha = 0.85f),
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(" ▾", color = TextSecondary)
                        }
                        DropdownMenu(expanded = pickerOpen, onDismissRequest = { pickerOpen = false }) {
                            DropdownMenuItem(
                                text = { Text("No monitor") },
                                onClick = {
                                    pickerOpen = false
                                    set("sensor_mac", "")
                                },
                            )
                            sensors.forEach { sensor ->
                                val temp = sensor.reading?.tempC?.let { " (${formatF(it)}F)" } ?: ""
                                val inUse = if (sensor.zoneSerial != null && sensor.zoneSerial != zone.serial) " · in use" else ""
                                DropdownMenuItem(
                                    text = { Text(sensor.name + temp + inUse) },
                                    onClick = {
                                        pickerOpen = false
                                        set("sensor_mac", sensor.mac)
                                    },
                                )
                            }
                        }
                    }
                    PillButton(
                        label = if (settings.automationEnabled) "Auto on" else "Auto off",
                        selected = settings.automationEnabled,
                        selectedColor = Emerald,
                        enabled = !busy && !settings.sensorMac.isNullOrEmpty(),
                    ) { set("automation_enabled", !settings.automationEnabled) }
                }

                Text(
                    text = buildString {
                        append("Heat ${settings.heatOnTempF}–${settings.heatOffTempF}°F")
                        if (settings.coolEnabled) append(" · Cool ${settings.coolOffTempF}–${settings.coolOnTempF}°F")
                        append(if (showBands) "  ▲" else "  ▼")
                    },
                    fontSize = 12.sp,
                    fontWeight = FontWeight.Bold,
                    color = TextSecondary,
                    modifier = Modifier
                        .clickable { showBands = !showBands }
                        .padding(vertical = 8.dp),
                )

                if (showBands) {
                    BandRow("Heat on at", settings.heatOnTempF, busy) { set("heat_on_temp_f", it) }
                    BandRow("Heat off at", settings.heatOffTempF, busy) { set("heat_off_temp_f", it) }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        SectionLabel("Cooling")
                        Spacer(Modifier.weight(1f))
                        Checkbox(
                            checked = settings.coolEnabled,
                            enabled = !busy,
                            onCheckedChange = { set("cool_enabled", it) },
                            colors = CheckboxDefaults.colors(checkedColor = Blue),
                        )
                    }
                    if (settings.coolEnabled) {
                        BandRow("Cool off at", settings.coolOffTempF, busy) { set("cool_off_temp_f", it) }
                        BandRow("Cool on at", settings.coolOnTempF, busy) { set("cool_on_temp_f", it) }
                    }
                }

                if (zone.automationStatus != null || heldUntil != null) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            text = if (heldUntil != null) {
                                "Held until ${timeOf(heldUntil)}"
                            } else {
                                zone.automationStatus.orEmpty() +
                                    if (!controlEnabled && settings.automationEnabled) " (dry run)" else ""
                            },
                            fontSize = 12.sp,
                            color = if (heldUntil != null) Amber else TextSecondary,
                            modifier = Modifier.weight(1f),
                        )
                        if (heldUntil != null) {
                            TextButton(onClick = onResume, enabled = !busy) { Text("Resume", color = Amber) }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun BandRow(label: String, value: Int, busy: Boolean, onChange: (Int) -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(vertical = 2.dp)) {
        SectionLabel(label)
        Spacer(Modifier.weight(1f))
        Stepper(
            value = "$value°F",
            enabled = !busy,
            onDown = { onChange(value - 1) },
            onUp = { onChange(value + 1) },
        )
    }
}

@Composable
private fun Stepper(value: String, enabled: Boolean, onDown: () -> Unit, onUp: () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        StepButton("−", enabled, onDown)
        Text(
            value,
            fontSize = 14.sp,
            color = TextPrimary,
            modifier = Modifier
                .widthIn(min = 64.dp)
                .padding(horizontal = 4.dp),
            textAlign = androidx.compose.ui.text.style.TextAlign.Center,
        )
        StepButton("+", enabled, onUp)
    }
}

@Composable
private fun StepButton(label: String, enabled: Boolean, onClick: () -> Unit) {
    Button(
        onClick = onClick,
        enabled = enabled,
        modifier = Modifier.size(36.dp),
        shape = RoundedCornerShape(8.dp),
        contentPadding = androidx.compose.foundation.layout.PaddingValues(0.dp),
        colors = ButtonDefaults.buttonColors(containerColor = Border, contentColor = TextPrimary),
    ) {
        Text(label, fontWeight = FontWeight.Bold, fontSize = 16.sp)
    }
}

// --- Air monitors ----------------------------------------------------------

@Composable
fun SensorRow(sensor: HouseSensor, zoneName: String?, onRename: (String) -> Unit) {
    var editing by remember { mutableStateOf(false) }
    val reading = sensor.reading

    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 10.dp),
    ) {
        Column(
            Modifier
                .weight(1f)
                .clickable { editing = true },
        ) {
            Text("${sensor.name} ✎", fontWeight = FontWeight.Bold, fontSize = 14.sp, color = TextPrimary.copy(alpha = 0.85f))
            Text(
                text = buildString {
                    append(if (zoneName != null) "Drives $zoneName" else "Not paired")
                    reading?.battery?.let { append(" · battery $it%") }
                },
                fontSize = 11.sp,
                color = TextSecondary,
            )
        }
        if (sensor.stale) {
            Text(
                text = reading?.let { "OFFLINE · ${ago(it.receivedAt)}" } ?: "NO DATA YET",
                fontSize = 11.sp,
                fontWeight = FontWeight.Bold,
                color = Red,
            )
        } else {
            Text("${formatF(reading?.tempC)}F", fontWeight = FontWeight.Bold, fontSize = 14.sp, color = TextPrimary)
            Spacer(Modifier.width(10.dp))
            Text("${reading?.humidity?.let { "%.0f".format(it) } ?: "—"}%", fontSize = 13.sp, color = TextSecondary)
            Spacer(Modifier.width(10.dp))
            Text(
                "${reading?.co2Ppm ?: "—"} ppm",
                fontSize = 13.sp,
                fontWeight = FontWeight.Bold,
                color = co2Color(reading?.co2Ppm),
            )
        }
    }

    if (editing) {
        var draft by remember { mutableStateOf(sensor.name) }
        AlertDialog(
            onDismissRequest = { editing = false },
            title = { Text("Rename monitor") },
            text = {
                OutlinedTextField(
                    value = draft,
                    onValueChange = { draft = it.take(40) },
                    singleLine = true,
                )
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        editing = false
                        onRename(draft)
                    },
                    enabled = draft.isNotBlank(),
                ) { Text("Save", color = Emerald) }
            },
            dismissButton = {
                TextButton(onClick = { editing = false }) { Text("Cancel", color = TextSecondary) }
            },
        )
    }
}

// --- Recent changes --------------------------------------------------------

@Composable
fun ActionRow(action: HouseAction) {
    Row(Modifier.padding(vertical = 3.dp)) {
        Text(
            text = buildString {
                append(action.zoneName ?: action.zoneSerial)
                append(" → ")
                append(action.action)
                action.setpointC?.let { append(" ${formatF(it, 0)}F") }
                append(" · ")
                append(action.source)
                action.reason?.let { append(": $it") }
            },
            fontSize = 12.sp,
            color = TextPrimary.copy(alpha = 0.8f),
            modifier = Modifier.weight(1f),
        )
        Text(
            // "2026-12-09 14:25:54" → "12-09 14:25"
            action.timestamp.let { if (it.length >= 16) it.substring(5, 16) else it },
            fontSize = 11.sp,
            color = TextSecondary,
            modifier = Modifier.padding(start = 8.dp),
        )
    }
}
