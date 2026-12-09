package com.rajesh.home.ui

import androidx.compose.ui.graphics.Color
import com.rajesh.oa.core.ui.theme.Emerald
import com.rajesh.oa.core.ui.theme.Orange
import com.rajesh.oa.core.ui.theme.Red
import com.rajesh.oa.core.ui.theme.TextSecondary
import com.rajesh.oa.core.ui.theme.Yellow
import java.text.DateFormat
import java.util.Date
import kotlin.math.roundToInt

fun cToF(c: Double): Double = c * 9.0 / 5.0 + 32.0

/** `21.5` °C → `70.7°`; null → `—`. */
fun formatF(c: Double?, digits: Int = 1): String =
    c?.let { "%.${digits}f°".format(cToF(it)) } ?: "—"

fun co2Color(ppm: Int?): Color = when {
    ppm == null -> TextSecondary
    ppm < 800 -> Emerald
    ppm < 1200 -> Yellow
    ppm < 2000 -> Orange
    else -> Red
}

/** Unix seconds → local clock time, e.g. `3:42 PM`. */
fun timeOf(unixSeconds: Double): String =
    DateFormat.getTimeInstance(DateFormat.SHORT).format(Date((unixSeconds * 1000).toLong()))

fun ago(unixSeconds: Double): String {
    val seconds = (System.currentTimeMillis() / 1000.0 - unixSeconds).coerceAtLeast(0.0)
    return when {
        seconds < 90 -> "${seconds.roundToInt()}s ago"
        seconds < 5400 -> "${(seconds / 60).roundToInt()}m ago"
        else -> "${(seconds / 3600).roundToInt()}h ago"
    }
}
