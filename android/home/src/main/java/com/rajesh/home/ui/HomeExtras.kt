package com.rajesh.home.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Bed
import androidx.compose.material.icons.rounded.Bedtime
import androidx.compose.material.icons.rounded.Grass
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.MeetingRoom
import androidx.compose.material.icons.rounded.Park
import androidx.compose.material.icons.rounded.Spa
import androidx.compose.material.icons.rounded.WbSunny
import androidx.compose.material.icons.rounded.Weekend
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameMillis
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.rajesh.home.data.HousePollen
import com.rajesh.home.data.HouseGroup
import com.rajesh.home.data.HouseScene
import com.rajesh.home.data.PollenLevel
import com.rajesh.home.data.TempUnit
import com.rajesh.home.data.ZoneHistory
import kotlin.math.sin
import kotlin.random.Random

// --- Scenes --------------------------------------------------------------------

@Composable
fun SceneTile(scene: HouseScene, busy: Boolean, enabled: Boolean, onRun: () -> Unit, modifier: Modifier = Modifier) {
    val night = scene.id.contains("night", ignoreCase = true) || scene.name.contains("night", ignoreCase = true)
    Tile(modifier = modifier, onClick = if (enabled && !busy) onRun else null) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(
                modifier = Modifier
                    .size(38.dp)
                    .clip(CircleShape)
                    .background(Color(0xFF5E5CE6)),
                contentAlignment = Alignment.Center,
            ) {
                if (busy) {
                    CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp, color = Color.White)
                } else {
                    Icon(
                        if (night) Icons.Rounded.Bedtime else Icons.Rounded.WbSunny,
                        contentDescription = null,
                        tint = Color.White,
                        modifier = Modifier.size(21.dp),
                    )
                }
            }
            Spacer(Modifier.width(12.dp))
            Column {
                Text(scene.name, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, color = HomeColors.Label)
                Text(if (busy) "Running…" else "Tap to run", fontSize = 13.sp, color = HomeColors.Secondary)
            }
        }
    }
}

private fun groupIcon(group: HouseGroup): ImageVector {
    val words = (group.id + " " + group.name).lowercase()
    return when {
        "bed" in words -> Icons.Rounded.Bed
        "living" in words -> Icons.Rounded.Weekend
        "house" in words || "home" in words -> Icons.Rounded.Home
        else -> Icons.Rounded.MeetingRoom
    }
}

/**
 * Rooms turned on or off together, a sibling of the scene tiles. [onCount] of
 * [roomCount] rooms are on now; On brings the rest to their one-tap setting.
 */
@Composable
fun GroupTile(
    group: HouseGroup,
    onCount: Int,
    roomCount: Int,
    direction: String?,
    onSet: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
) {
    val allOn = onCount == roomCount
    val onColor = directionColor(direction)
    Tile(modifier = modifier) {
        Column {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box(
                    modifier = Modifier
                        .size(38.dp)
                        .clip(CircleShape)
                        .background(if (onCount > 0) onColor else HomeColors.TileRaised),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        groupIcon(group),
                        contentDescription = null,
                        tint = if (onCount > 0) Color.White else HomeColors.Secondary,
                        modifier = Modifier.size(21.dp),
                    )
                }
                Spacer(Modifier.width(12.dp))
                Column {
                    Text(
                        group.name,
                        fontSize = 17.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = HomeColors.Label,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        when {
                            onCount == 0 -> "Off"
                            allOn -> if (roomCount == 1) "On" else "All on"
                            else -> "$onCount of $roomCount on"
                        },
                        fontSize = 13.sp,
                        color = HomeColors.Secondary,
                    )
                }
            }
            Spacer(Modifier.height(12.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                GroupButton("On", lit = allOn, modifier = Modifier.weight(1f)) { onSet(true) }
                GroupButton("Off", lit = onCount == 0, modifier = Modifier.weight(1f)) { onSet(false) }
            }
        }
    }
}

@Composable
private fun GroupButton(label: String, lit: Boolean, modifier: Modifier = Modifier, onClick: () -> Unit) {
    Box(
        modifier = modifier
            .height(36.dp)
            .clip(CircleShape)
            .background(if (lit) HomeColors.TileActive else HomeColors.TileRaised)
            .clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            label,
            fontSize = 15.sp,
            fontWeight = FontWeight.SemiBold,
            color = if (lit) HomeColors.LabelDark else HomeColors.Label,
        )
    }
}

// --- Pollen --------------------------------------------------------------------

private fun pollenColor(index: Int?): Color = when (index) {
    null, 0 -> HomeColors.Secondary
    1 -> HomeColors.Locked
    2 -> Color(0xFFFFD60A)
    3 -> HomeColors.Heat
    else -> HomeColors.Alert
}

private fun pollenIcon(code: String): ImageVector = when (code) {
    "TREE" -> Icons.Rounded.Park
    "GRASS" -> Icons.Rounded.Grass
    else -> Icons.Rounded.Spa
}

@Composable
fun PollenTile(pollen: HousePollen) {
    Tile(modifier = Modifier.fillMaxWidth()) {
        Column {
            Text("Pollen today", fontSize = 17.sp, fontWeight = FontWeight.SemiBold, color = HomeColors.Label)
            Spacer(Modifier.height(12.dp))
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
                pollen.types.forEach { PollenStat(it) }
            }
            if (pollen.plants.isNotEmpty()) {
                Spacer(Modifier.height(12.dp))
                Text(
                    "Mostly " + pollen.plants.take(3).joinToString(", ") { it.name.lowercase() },
                    fontSize = 13.sp,
                    color = HomeColors.Secondary,
                )
            }
        }
    }
}

@Composable
private fun PollenStat(level: PollenLevel) {
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Icon(pollenIcon(level.code), contentDescription = null, tint = pollenColor(level.index), modifier = Modifier.size(22.dp))
        Spacer(Modifier.height(4.dp))
        Text(
            when {
                level.index == null -> "Out of season"
                else -> level.category ?: "Index ${level.index}"
            },
            fontSize = 15.sp,
            fontWeight = FontWeight.SemiBold,
            color = if (level.index == null) HomeColors.Secondary else HomeColors.Label,
        )
        Text(level.name, fontSize = 12.sp, color = HomeColors.Secondary)
    }
}

// --- History -------------------------------------------------------------------

/**
 * The room's temperature over the last day, with the set temperature dashed
 * and the stretches the unit was heating or cooling shaded.
 */
@Composable
fun HistoryChart(history: ZoneHistory, unit: TempUnit) {
    val temps = history.points.mapNotNull { point -> point.tempC?.let { point.at to it } }
    if (temps.size < 2) return
    fun display(c: Double) = if (unit == TempUnit.F) cToF(c) else c
    val targetDisplay = if (unit == TempUnit.F) history.targetTempF.toDouble() else fToC(history.targetTempF.toDouble())
    val showTarget = history.mode != "off"
    val values = temps.map { display(it.second) }
    val low = (values + if (showTarget) listOf(targetDisplay) else emptyList()).min() - 1.0
    val high = (values + if (showTarget) listOf(targetDisplay) else emptyList()).max() + 1.0
    val end = System.currentTimeMillis() / 1000.0
    val start = end - history.hours * 3600.0

    // Heat or cool from a command until the next off.
    val spans = mutableListOf<Triple<Double, Double, Color>>()
    var openAt: Double? = null
    var openColor = HomeColors.Heat
    for (action in history.actions) {
        when (action.action) {
            "heat", "cool" -> {
                openAt?.let { spans += Triple(it, action.at, openColor) }
                openAt = action.at
                openColor = if (action.action == "heat") HomeColors.Heat else HomeColors.Cool
            }
            "off" -> {
                openAt?.let { spans += Triple(it, action.at, openColor) }
                openAt = null
            }
        }
    }
    openAt?.let { spans += Triple(it, end, openColor) }

    Column(Modifier.fillMaxWidth()) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.Bottom) {
            Text("Last ${history.hours} hours", fontSize = 15.sp, fontWeight = FontWeight.SemiBold, color = HomeColors.Label)
            Spacer(Modifier.weight(1f))
            Text(
                "%.0f° – %.0f°".format(values.min(), values.max()),
                fontSize = 13.sp,
                color = HomeColors.Secondary,
            )
        }
        Spacer(Modifier.height(10.dp))
        Canvas(
            Modifier
                .fillMaxWidth()
                .height(120.dp),
        ) {
            fun x(at: Double) = ((at - start) / (end - start)).toFloat().coerceIn(0f, 1f) * size.width
            fun y(value: Double) = (1f - ((value - low) / (high - low)).toFloat()) * size.height
            spans.forEach { (from, to, color) ->
                drawRect(color.copy(alpha = 0.16f), Offset(x(from), 0f), Size(x(to) - x(from), size.height))
            }
            if (showTarget) {
                drawLine(
                    HomeColors.Secondary,
                    Offset(0f, y(targetDisplay)),
                    Offset(size.width, y(targetDisplay)),
                    strokeWidth = 1.5.dp.toPx(),
                    pathEffect = PathEffect.dashPathEffect(floatArrayOf(8f, 8f)),
                )
            }
            val path = Path()
            temps.forEachIndexed { index, (at, c) ->
                val point = Offset(x(at), y(display(c)))
                if (index == 0) path.moveTo(point.x, point.y) else path.lineTo(point.x, point.y)
            }
            drawPath(path, HomeColors.Label, style = Stroke(width = 2.5.dp.toPx(), cap = StrokeCap.Round))
        }
        Row(Modifier.fillMaxWidth()) {
            Text("${history.hours} h ago", fontSize = 11.sp, color = HomeColors.Secondary)
            Spacer(Modifier.weight(1f))
            Text("now", fontSize = 11.sp, color = HomeColors.Secondary)
        }
    }
}

// --- Hearts ----------------------------------------------------------------------

private data class FallingHeart(
    val x: Float,
    val delayMs: Long,
    val durationMs: Long,
    val sizeDp: Float,
    val sway: Float,
    val spin: Float,
    val color: Color,
)

private val heartColors = listOf(
    Color(0xFFFF2D55),
    Color(0xFFFF375F),
    Color(0xFFFF6482),
    Color(0xFFFF9FB2),
    Color(0xFFE0115F),
)

/** A shower of hearts over everything, once each time [trigger] goes up and [claim] agrees. */
@Composable
fun HeartsRain(trigger: Int, claim: (Int) -> Boolean) {
    if (trigger == 0) return
    val heartPath = remember {
        // The Material heart, in a 24-unit box.
        PathParser().parsePathString(
            "M12 21.35l-1.45-1.32C5.4 15.36 2 12.28 2 8.5 2 5.42 4.42 3 7.5 3c1.74 0 3.41.81 4.5 2.09" +
                "C13.09 3.81 14.76 3 16.5 3 19.58 3 22 5.42 22 8.5c0 3.78-3.4 6.86-8.55 11.54L12 21.35z",
        ).toPath()
    }
    var hearts by remember { mutableStateOf<List<FallingHeart>>(emptyList()) }
    var elapsed by remember { mutableLongStateOf(0L) }

    LaunchedEffect(trigger) {
        if (!claim(trigger)) return@LaunchedEffect
        val random = Random(System.nanoTime())
        hearts = List(48) {
            FallingHeart(
                x = random.nextFloat(),
                delayMs = random.nextLong(0, 1800),
                durationMs = random.nextLong(2200, 3600),
                sizeDp = 18f + random.nextFloat() * 26f,
                sway = 10f + random.nextFloat() * 30f,
                spin = -30f + random.nextFloat() * 60f,
                color = heartColors[random.nextInt(heartColors.size)],
            )
        }
        val startedAt = withFrameMillis { it }
        val total = hearts.maxOf { it.delayMs + it.durationMs }
        do {
            elapsed = withFrameMillis { it } - startedAt
        } while (elapsed < total)
        hearts = emptyList()
    }

    if (hearts.isEmpty()) return
    Canvas(Modifier.fillMaxSize()) {
        hearts.forEach { heart ->
            val t = (elapsed - heart.delayMs).toFloat() / heart.durationMs
            if (t < 0f || t > 1f) return@forEach
            val sizePx = heart.sizeDp.dp.toPx()
            val x = heart.x * size.width + sin(t * 6f) * heart.sway.dp.toPx()
            val y = -sizePx + t * (size.height + sizePx * 2)
            val alpha = if (t > 0.8f) (1f - t) / 0.2f else 1f
            translate(x - sizePx / 2, y) {
                rotate(heart.spin * t, pivot = Offset(sizePx / 2, sizePx / 2)) {
                    scale(sizePx / 24f, pivot = Offset.Zero) {
                        drawPath(heartPath, heart.color, alpha = alpha)
                    }
                }
            }
        }
    }
}
