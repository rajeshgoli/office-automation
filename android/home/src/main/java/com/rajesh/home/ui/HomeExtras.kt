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
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.PowerSettingsNew
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.rememberModalBottomSheetState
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

private fun groupIcon(group: HouseGroup?): ImageVector {
    group ?: return Icons.Rounded.PowerSettingsNew
    val words = (group.id + " " + group.name).lowercase()
    return when {
        "bed" in words -> Icons.Rounded.Bed
        "living" in words -> Icons.Rounded.Weekend
        "house" in words || "home" in words -> Icons.Rounded.Home
        else -> Icons.Rounded.MeetingRoom
    }
}

/** One choice in the area picker: a group of rooms, or everything off. */
data class AreaChoice(val id: String, val name: String, val group: HouseGroup?, val rooms: List<String>)

/**
 * Which part of the house runs, as one control: Off, or one group of rooms
 * with every other room off. [currentId] is the choice matching the rooms on
 * now, null for any other mix; [suggestedId] is the server's suggestion for
 * this time of day.
 */
@Composable
fun AreaTile(
    choices: List<AreaChoice>,
    currentId: String?,
    suggestedId: String?,
    onCount: Int,
    direction: String?,
    onOpen: () -> Unit,
    onPick: (AreaChoice) -> Unit,
) {
    val current = choices.firstOrNull { it.id == currentId }
    val suggested = choices.firstOrNull { it.id == suggestedId }?.takeIf { it.id != currentId }
    val running = onCount > 0
    Tile(modifier = Modifier.fillMaxWidth(), onClick = onOpen) {
        Column {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box(
                    modifier = Modifier
                        .size(38.dp)
                        .clip(CircleShape)
                        .background(if (running) directionColor(direction) else HomeColors.TileRaised),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        groupIcon(current?.group),
                        contentDescription = null,
                        tint = if (running) Color.White else HomeColors.Secondary,
                        modifier = Modifier.size(21.dp),
                    )
                }
                Spacer(Modifier.width(12.dp))
                Column(Modifier.weight(1f)) {
                    Text(
                        when {
                            current != null -> current.name
                            onCount == 1 -> "1 room on"
                            else -> "$onCount rooms on"
                        },
                        fontSize = 17.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = HomeColors.Label,
                    )
                    Text(
                        when {
                            !running -> "Heating and cooling are off"
                            direction == "cool" -> "Cooling the house"
                            else -> "Heating the house"
                        },
                        fontSize = 13.sp,
                        color = HomeColors.Secondary,
                    )
                }
                Icon(Icons.Rounded.ChevronRight, contentDescription = "Change", tint = HomeColors.Secondary)
            }
            if (suggested != null) {
                Spacer(Modifier.height(12.dp))
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(40.dp)
                        .clip(CircleShape)
                        .background(HomeColors.TileRaised)
                        .clickable { onPick(suggested) },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        "Suggested now: ${suggested.name}",
                        fontSize = 15.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = HomeColors.Label,
                    )
                }
            }
        }
    }
}

/** The area choices, full names and the rooms each turns on. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AreaSheet(
    choices: List<AreaChoice>,
    currentId: String?,
    suggestedId: String?,
    direction: String?,
    onPick: (AreaChoice) -> Unit,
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
                .navigationBarsPadding()
                .padding(start = 16.dp, end = 16.dp, bottom = 16.dp),
        ) {
            Text(
                if (direction == "cool") "Where should it be cool?" else "Where should it be warm?",
                fontSize = 22.sp,
                fontWeight = FontWeight.Bold,
                modifier = Modifier.padding(start = 8.dp, bottom = 4.dp),
            )
            Text(
                "Rooms not in your choice turn off.",
                fontSize = 14.sp,
                color = HomeColors.Secondary,
                modifier = Modifier.padding(start = 8.dp, bottom = 12.dp),
            )
            choices.forEach { choice ->
                val selected = choice.id == currentId
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(14.dp))
                        .background(if (selected) HomeColors.TileRaised else Color.Transparent)
                        .clickable { onPick(choice) }
                        .padding(horizontal = 8.dp, vertical = 10.dp),
                ) {
                    Box(
                        modifier = Modifier
                            .size(38.dp)
                            .clip(CircleShape)
                            .background(
                                if (selected && choice.group != null) directionColor(direction) else HomeColors.TileRaised,
                            ),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(
                            groupIcon(choice.group),
                            contentDescription = null,
                            tint = if (selected && choice.group != null) Color.White else HomeColors.Label,
                            modifier = Modifier.size(21.dp),
                        )
                    }
                    Spacer(Modifier.width(12.dp))
                    Column(Modifier.weight(1f)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(choice.name, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
                            if (choice.id == suggestedId) {
                                Spacer(Modifier.width(8.dp))
                                Text(
                                    "SUGGESTED",
                                    fontSize = 11.sp,
                                    letterSpacing = 0.5.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    color = HomeColors.Auto,
                                )
                            }
                        }
                        Text(
                            if (choice.group == null) "Every room off" else choice.rooms.joinToString(", "),
                            fontSize = 13.sp,
                            color = HomeColors.Secondary,
                        )
                    }
                    if (selected) {
                        Icon(Icons.Rounded.Check, contentDescription = "Selected", tint = HomeColors.Label)
                    }
                }
            }
        }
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

/** Which reading the room's history chart shows. */
enum class HistoryMetric(val title: String) {
    Temperature("Temperature"),
    Co2("CO₂"),
    Dust("Dust (PM2.5)"),
    Humidity("Humidity"),
}

/** The chart's points for [metric], in display units. */
fun historyValues(history: ZoneHistory, metric: HistoryMetric, unit: TempUnit): List<Pair<Double, Double>> =
    history.points.mapNotNull { point ->
        when (metric) {
            HistoryMetric.Temperature -> point.tempC?.let { if (unit == TempUnit.F) cToF(it) else it }
            HistoryMetric.Co2 -> point.co2Ppm
            HistoryMetric.Dust -> point.pm25
            HistoryMetric.Humidity -> point.humidity
        }?.let { point.at to it }
    }

/**
 * One reading over the last day. For temperature, the set temperature is
 * dashed and the stretches the unit was heating or cooling are shaded.
 */
@Composable
fun HistoryChart(history: ZoneHistory, unit: TempUnit, metric: HistoryMetric = HistoryMetric.Temperature) {
    val temps = historyValues(history, metric, unit)
    if (temps.size < 2) return
    fun display(value: Double) = value
    val isTemp = metric == HistoryMetric.Temperature
    val targetDisplay = if (unit == TempUnit.F) history.targetTempF.toDouble() else fToC(history.targetTempF.toDouble())
    val showTarget = isTemp && history.mode != "off"
    val values = temps.map { it.second }
    val pad = when (metric) {
        HistoryMetric.Temperature -> 1.0
        HistoryMetric.Co2 -> 50.0
        HistoryMetric.Dust -> 2.0
        HistoryMetric.Humidity -> 3.0
    }
    val low = ((values + if (showTarget) listOf(targetDisplay) else emptyList()).min() - pad)
        .let { if (isTemp) it else it.coerceAtLeast(0.0) }
    val high = (values + if (showTarget) listOf(targetDisplay) else emptyList()).max() + pad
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
    if (!isTemp) spans.clear()
    val range = when (metric) {
        HistoryMetric.Temperature -> "%.0f° – %.0f°".format(values.min(), values.max())
        HistoryMetric.Co2 -> "%.0f – %.0f ppm".format(values.min(), values.max())
        HistoryMetric.Dust -> "%.0f – %.0f µg/m³".format(values.min(), values.max())
        HistoryMetric.Humidity -> "%.0f – %.0f%%".format(values.min(), values.max())
    }

    Column(Modifier.fillMaxWidth()) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.Bottom) {
            Text(
                "${metric.title} · last ${history.hours} hours",
                fontSize = 15.sp,
                fontWeight = FontWeight.SemiBold,
                color = HomeColors.Label,
            )
            Spacer(Modifier.weight(1f))
            Text(
                range,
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
