package com.rajesh.home.ui

import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import com.rajesh.home.data.HouseLock
import com.rajesh.home.data.HouseSnapshot
import com.rajesh.home.data.HouseZone
import com.rajesh.home.data.RoomMode
import com.rajesh.home.data.TempUnit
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

fun fToC(f: Double): Double = (f - 32.0) * 5.0 / 9.0

/** The unit this phone shows temperatures in. */
val LocalTempUnit = staticCompositionLocalOf { TempUnit.F }

/** A measured temperature: whole degrees on tiles, one decimal in the room sheet. */
fun roomTemp(c: Double?, unit: TempUnit, precise: Boolean = false): String {
    c ?: return "–"
    val value = if (unit == TempUnit.F) cToF(c) else c
    return if (precise) "%.1f°".format(value) else "${value.roundToInt()}°"
}

/**
 * A set temperature, kept in whole °F on the server. In Celsius it shows to
 * the nearest half degree, the way thermostats show it: 69 °F → `20.5°`.
 */
fun setTemp(f: Int, unit: TempUnit): String {
    if (unit == TempUnit.F) return "$f°"
    val halves = (fToC(f.toDouble()) * 2).roundToInt()
    return if (halves % 2 == 0) "${halves / 2}°" else "${halves / 2}.5°"
}

/** A band edge, a set temperature plus or minus the half width: one decimal. */
fun bandTemp(f: Double, unit: TempUnit): String =
    "%.1f°".format(if (unit == TempUnit.F) f else fToC(f))

/** Unix seconds → local clock time, e.g. `3:42 PM`. */
fun timeOf(unixSeconds: Double): String =
    DateFormat.getTimeInstance(DateFormat.SHORT).format(Date((unixSeconds * 1000).toLong()))

/** A one- or two-word verdict and its colour. */
data class AirLevel(val label: String, val color: Color, val rank: Int)

/** How fresh the air is, from CO₂: it builds up when a closed room is occupied. */
fun freshness(ppm: Int?): AirLevel? = when {
    ppm == null -> null
    ppm < 800 -> AirLevel("Fresh", HomeColors.Locked, 0)
    ppm < 1200 -> AirLevel("Okay", HomeColors.Secondary, 1)
    ppm < 2000 -> AirLevel("Stale", HomeColors.Heat, 2)
    else -> AirLevel("Very stale", HomeColors.Alert, 3)
}

/**
 * Dust and other particles in the air, from PM2.5 and PM10 against the US
 * EPA's daily breakpoints (good / moderate / sensitive groups / unhealthy).
 * The worse of the two counts.
 */
fun particles(pm25: Int?, pm10: Int?): AirLevel? {
    if (pm25 == null && pm10 == null) return null
    val fine = when {
        pm25 == null -> 0
        pm25 <= 9 -> 0
        pm25 <= 35 -> 1
        pm25 <= 55 -> 2
        else -> 3
    }
    val coarse = when {
        pm10 == null -> 0
        pm10 <= 54 -> 0
        pm10 <= 154 -> 1
        pm10 <= 254 -> 2
        else -> 3
    }
    return when (maxOf(fine, coarse)) {
        0 -> AirLevel("Clean", HomeColors.Locked, 0)
        1 -> AirLevel("Some dust", HomeColors.Secondary, 1)
        2 -> AirLevel("Dusty", HomeColors.Heat, 2)
        else -> AirLevel("Very dusty", HomeColors.Alert, 3)
    }
}

/** Humidity in words: 30–50 % keeps dust mites and mould down. */
fun humidityNote(percent: Double?): String? = when {
    percent == null -> null
    percent < 30 -> "Dry"
    percent <= 50 -> "Comfortable"
    percent <= 60 -> "A bit humid"
    else -> "Humid"
}

/** The colour of "on" while the house heats ("heat") or cools ("cool"). */
fun directionColor(direction: String?): Color = if (direction == "cool") HomeColors.Cool else HomeColors.Heat

/** An on room that is resting is green whatever it was saved as; running rooms take the heat or cool colour. */
fun modeColor(mode: RoomMode): Color = when (mode) {
    RoomMode.Off -> HomeColors.Label
    else -> HomeColors.Auto
}

/** One line under a room's name: what it is doing, in plain words. */
fun roomStatus(zone: HouseZone, mode: RoomMode, targetF: Int, unit: TempUnit): String {
    val target = setTemp(targetF, unit)
    return when {
        !zone.connected -> "Not responding"
        zone.pausedByKumo -> when (zone.mode) {
            "off" -> "Off · set by hand"
            "heat" -> "Heating · set by hand"
            "cool" -> "Cooling · set by hand"
            else -> "On · set by hand"
        }
        mode == RoomMode.Off -> if (zone.activity == "off") "Off" else "Off · unit running"
        zone.warmUp != null -> "Warming up to ${setTemp(zone.warmUp.targetTempF, unit)}"
        zone.activity == "heating" -> "Heating to $target"
        zone.activity == "cooling" -> "Cooling to $target"
        else -> "On · set to $target"
    }
}

/** What a room set to [targetF] warms up to first; null when it can't, as while the house cools. */
fun warmUpFirstTarget(house: HouseSnapshot, targetF: Int): Int? =
    minOf(targetF + house.warmUpBoostF, house.warmUpMaxF).takeIf { it > targetF && house.direction != "cool" }

/** What the front door tile says; [sending] is the state a command on its way asks for (true locks). */
fun lockStatus(lock: HouseLock, sending: Boolean?): String = when {
    sending != null -> if (sending) "Locking…" else "Unlocking…"
    lock.locked == true && !lock.confirmed -> "Locked · waiting for the lock to confirm"
    lock.locked == true -> "Locked"
    lock.locked == false -> "Unlocked"
    lock.online == false -> "Not responding"
    else -> "Can't tell if it's locked"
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
