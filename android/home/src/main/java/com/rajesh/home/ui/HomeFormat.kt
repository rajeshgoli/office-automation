package com.rajesh.home.ui

import androidx.compose.ui.graphics.Color
import com.rajesh.home.data.HouseLock
import com.rajesh.home.data.HouseZone
import com.rajesh.home.data.RoomMode
import java.text.DateFormat
import java.util.Date
import kotlin.math.roundToInt

/** The house app's palette: true black, layered greys and a few system accents. */
object HomeColors {
    val Background = Color(0xFF000000)
    val BackgroundTop = Color(0xFF14171F)
    val Tile = Color(0xFF1C1C1E)
    val TileRaised = Color(0xFF2C2C2E)
    val TileActive = Color(0xFFF2F2F7)
    val Separator = Color(0xFF38383A)
    val Label = Color(0xFFFFFFFF)
    val LabelDark = Color(0xFF1C1C1E)
    val Secondary = Color(0xFF8E8E93)
    val SecondaryDark = Color(0xFF6C6C70)
    val Heat = Color(0xFFFF9F0A)
    val Cool = Color(0xFF40C8E0)
    val Auto = Color(0xFF30D158)
    val Locked = Color(0xFF30D158)
    val Unlocked = Color(0xFFFF9F0A)
    val Alert = Color(0xFFFF453A)
}

fun cToF(c: Double): Double = c * 9.0 / 5.0 + 32.0

/** Whole degrees for tiles: `20.2` °C → `68°`. */
fun wholeF(c: Double?): String = c?.let { "${cToF(it).roundToInt()}°" } ?: "–"

/** One decimal for the detail sheet: `20.2` °C → `68.4°`. */
fun preciseF(c: Double?): String = c?.let { "%.1f°".format(cToF(it)) } ?: "–"

/** Unix seconds → local clock time, e.g. `3:42 PM`. */
fun timeOf(unixSeconds: Double): String =
    DateFormat.getTimeInstance(DateFormat.SHORT).format(Date((unixSeconds * 1000).toLong()))

/** How the air feels, from CO₂. */
fun airQuality(ppm: Int?): Pair<String, Color>? = when {
    ppm == null -> null
    ppm < 800 -> "Fresh" to HomeColors.Locked
    ppm < 1200 -> "Okay" to HomeColors.Secondary
    ppm < 2000 -> "Stuffy" to HomeColors.Heat
    else -> "Poor" to HomeColors.Alert
}

fun modeColor(mode: RoomMode): Color = when (mode) {
    RoomMode.Heat -> HomeColors.Heat
    RoomMode.Cool -> HomeColors.Cool
    RoomMode.Auto -> HomeColors.Auto
    RoomMode.Off -> HomeColors.Label
}

/** One line under a room's name: what it is doing, in plain words. */
fun roomStatus(zone: HouseZone, mode: RoomMode, targetF: Int): String = when {
    !zone.connected -> "Not responding"
    mode == RoomMode.Off -> if (zone.activity == "off") "Off" else "Off · unit running"
    zone.activity == "heating" -> "Heating to $targetF°"
    zone.activity == "cooling" -> "Cooling to $targetF°"
    else -> "${mode.label} · set to $targetF°"
}

/** The line under the big "Home" title. */
fun houseSummary(lock: HouseLock?, zones: List<HouseZone>): String {
    val parts = mutableListOf<String>()
    when (lock?.locked) {
        true -> parts += "Front door locked"
        false -> parts += "Front door unlocked"
        null -> {}
    }
    val heating = zones.count { it.activity == "heating" }
    val cooling = zones.count { it.activity == "cooling" }
    if (heating > 0) parts += if (heating == 1) "1 room heating" else "$heating rooms heating"
    if (cooling > 0) parts += if (cooling == 1) "1 room cooling" else "$cooling rooms cooling"
    if (heating == 0 && cooling == 0 && zones.isNotEmpty()) parts += "Climate resting"
    return parts.joinToString(" · ")
}
