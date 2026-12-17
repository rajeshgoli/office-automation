package com.rajesh.home.ui

import android.app.DatePickerDialog
import android.app.TimePickerDialog
import android.text.format.DateFormat
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Remove
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.viewmodel.compose.viewModel
import com.rajesh.home.data.HouseRoutine
import com.rajesh.home.data.HouseRoutineRoom
import com.rajesh.home.data.HouseZone
import com.rajesh.home.data.TempUnit
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale

/** What a routine does to one room: leave it, turn it off, or turn it on. */
private enum class RoomStep(val label: String) { Skip("—"), Off("Off"), On("On") }

/** The house's routines: rooms set at times of day, every day, for every phone. */
@Composable
fun RoutinesScreen(onBack: () -> Unit, viewModel: HomeViewModel = viewModel()) {
    val snapshot by viewModel.snapshot.collectAsState()
    val unit by viewModel.unit.collectAsState()
    val roomNames by viewModel.roomNames.collectAsState()
    val busy by viewModel.routineBusy.collectAsState()
    val error by viewModel.routineError.collectAsState()
    // null: the list; "": a new routine; else the id being edited.
    var editingId by rememberSaveable { mutableStateOf<String?>(null) }

    // Keeps the list current, and loads it when the app comes back here
    // after Android closed it.
    LaunchedEffect(Unit) { viewModel.pollWhileVisible() }

    val zones = snapshot?.zones.orEmpty()
    val routines = snapshot?.routines.orEmpty()
    val paused = snapshot?.routinesPaused == true
    val pausedUntil = snapshot?.routinesPausedUntil
    fun nameOf(serial: String) =
        roomNames[serial] ?: zones.firstOrNull { it.serial == serial }?.name ?: "Unknown room"

    val editing = editingId
    if (editing != null) {
        val existing = routines.firstOrNull { it.id == editing }
        RoutineEditor(
            routine = existing,
            zones = zones,
            nameOf = ::nameOf,
            unit = unit,
            minF = snapshot?.minTargetTempF ?: 55,
            maxF = snapshot?.maxTargetTempF ?: 85,
            busy = busy,
            error = error,
            onCancel = {
                viewModel.clearRoutineError()
                editingId = null
            },
            onSave = { routine -> viewModel.saveRoutine(routine) { editingId = null } },
            onDelete = existing?.let { { viewModel.deleteRoutine(it.id) { editingId = null } } },
        )
        return
    }

    BackHandler(onBack = onBack)
    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(Brush.verticalGradient(0f to HomeColors.BackgroundTop, 0.35f to HomeColors.Background))
            .statusBarsPadding()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp)
            .padding(bottom = 32.dp),
    ) {
        IconButton(onClick = onBack, modifier = Modifier.padding(top = 4.dp)) {
            Icon(Icons.AutoMirrored.Rounded.ArrowBack, contentDescription = "Back", tint = HomeColors.Label)
        }
        Text(
            "Routines",
            fontSize = 34.sp,
            fontWeight = FontWeight.Bold,
            color = HomeColors.Label,
            modifier = Modifier.padding(start = 4.dp, bottom = 8.dp),
        )
        error?.let {
            Spacer(Modifier.height(8.dp))
            Notice(it, HomeColors.Alert) { viewModel.clearRoutineError() }
        }

        val context = LocalContext.current
        fun pickResumeDate() {
            val tomorrow = LocalDate.now().plusDays(1)
            val start = pausedUntil?.let { runCatching { LocalDate.parse(it) }.getOrNull() } ?: LocalDate.now().plusDays(7)
            DatePickerDialog(
                context,
                { _, year, month, day ->
                    val date = LocalDate.of(year, month + 1, day)
                    viewModel.pauseRoutines(true, date.format(DateTimeFormatter.ISO_LOCAL_DATE))
                },
                start.year,
                start.monthValue - 1,
                start.dayOfMonth,
            ).apply {
                datePicker.minDate = tomorrow.atStartOfDay(ZoneId.systemDefault()).toInstant().toEpochMilli()
            }.show()
        }

        GroupTitle("Pause")
        Group {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = 16.dp, end = 8.dp, top = 10.dp, bottom = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f)) {
                    Text("Pause all routines", fontSize = 17.sp, color = HomeColors.Label)
                    Text(
                        when {
                            !paused -> "For a vacation or a change of plans"
                            pausedUntil != null -> "Until ${dateLabel(pausedUntil)}"
                            else -> "Until you turn them back on"
                        },
                        fontSize = 14.sp,
                        color = if (paused) HomeColors.Heat else HomeColors.Secondary,
                    )
                }
                Switch(
                    checked = paused,
                    enabled = !busy && snapshot != null,
                    onCheckedChange = { on -> viewModel.pauseRoutines(on) },
                    colors = SwitchDefaults.colors(
                        checkedThumbColor = Color.White,
                        checkedTrackColor = HomeColors.Heat,
                        uncheckedThumbColor = Color.White,
                        uncheckedTrackColor = HomeColors.TileRaised,
                        uncheckedBorderColor = Color.Transparent,
                    ),
                )
            }
            if (paused) {
                RowDivider()
                SettingsRow(
                    title = if (pausedUntil != null) "Start again on ${dateLabel(pausedUntil)}" else "Start again on a date…",
                    titleColor = HomeColors.Cool,
                    onClick = ::pickResumeDate,
                )
                if (pausedUntil != null) {
                    RowDivider()
                    SettingsRow(
                        title = "No end date",
                        titleColor = HomeColors.Cool,
                        onClick = { viewModel.pauseRoutines(true) },
                    )
                }
            }
        }
        GroupFooter(
            if (paused) {
                "Rooms stay as they are while routines are paused." +
                    (pausedUntil?.let { " Routines run again from the start of ${dateLabel(it)}." } ?: "")
            } else {
                "Pausing keeps every routine; nothing runs until they start again."
            },
        )

        GroupTitle("Every day")
        Group {
            routines.forEachIndexed { index, routine ->
                if (index > 0) RowDivider()
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clickable { editingId = routine.id }
                        .padding(start = 16.dp, end = 8.dp, top = 10.dp, bottom = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f)) {
                        Text(
                            clockLabel(routine.at),
                            fontSize = 22.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = if (routine.enabled && !paused) HomeColors.Label else HomeColors.Secondary,
                        )
                        Text(
                            routineSummary(routine, ::nameOf, unit),
                            fontSize = 14.sp,
                            color = HomeColors.Secondary,
                        )
                    }
                    Switch(
                        checked = routine.enabled,
                        enabled = !busy,
                        onCheckedChange = { on -> viewModel.saveRoutine(routine.copy(enabled = on)) },
                        colors = SwitchDefaults.colors(
                            checkedThumbColor = Color.White,
                            checkedTrackColor = HomeColors.Locked,
                            uncheckedThumbColor = Color.White,
                            uncheckedTrackColor = HomeColors.TileRaised,
                            uncheckedBorderColor = Color.Transparent,
                        ),
                    )
                }
            }
            if (routines.isNotEmpty()) RowDivider()
            SettingsRow(title = "New routine", titleColor = HomeColors.Cool, onClick = { editingId = "" })
        }
        GroupFooter(
            "The house runs these every day, whether or not a phone is on. They're the same on every phone. " +
                "A room changed in the Kumo app or on the remote is set too.",
        )
    }
}

@Composable
private fun RoutineEditor(
    routine: HouseRoutine?,
    zones: List<HouseZone>,
    nameOf: (String) -> String,
    unit: TempUnit,
    minF: Int,
    maxF: Int,
    busy: Boolean,
    error: String?,
    onCancel: () -> Unit,
    onSave: (HouseRoutine) -> Unit,
    onDelete: (() -> Unit)?,
) {
    BackHandler(onBack = onCancel)
    val context = LocalContext.current
    var at by rememberSaveable { mutableStateOf(routine?.at ?: "07:00") }
    // Each room's step and set temperature, by serial; kept across rotation.
    val initial = remember(routine) { routine?.rooms.orEmpty().associateBy { it.serial } }
    var steps by rememberSaveable(routine?.id, stateSaver = stepsSaver) {
        mutableStateOf(
            zones.associate { zone ->
                zone.serial to when (initial[zone.serial]?.on) {
                    null -> RoomStep.Skip
                    true -> RoomStep.On
                    false -> RoomStep.Off
                }
            },
        )
    }
    var temps by rememberSaveable(routine?.id, stateSaver = tempsSaver) {
        mutableStateOf(
            zones.associate { zone ->
                zone.serial to (initial[zone.serial]?.targetTempF ?: zone.settings.targetTempF)
            },
        )
    }
    // Serials of the rooms that warm up first.
    var warmUps by rememberSaveable(routine?.id) {
        mutableStateOf(ArrayList(routine?.rooms.orEmpty().filter { it.warmUp }.map { it.serial }))
    }
    // Rooms the routine names that Kumo no longer reports are kept as they are.
    val unknownRooms = routine?.rooms.orEmpty().filter { room -> zones.none { it.serial == room.serial } }

    fun build(): HouseRoutine = HouseRoutine(
        id = routine?.id.orEmpty(),
        at = at,
        enabled = routine?.enabled ?: true,
        rooms = zones.mapNotNull { zone ->
            when (steps[zone.serial]) {
                RoomStep.Off -> HouseRoutineRoom(zone.serial, "off")
                RoomStep.On -> HouseRoutineRoom(
                    zone.serial,
                    "auto",
                    temps[zone.serial],
                    warmUp = zone.serial in warmUps,
                )
                else -> null
            }
        } + unknownRooms,
    )
    val canSave = !busy && steps.values.any { it != RoomStep.Skip }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(Brush.verticalGradient(0f to HomeColors.BackgroundTop, 0.35f to HomeColors.Background))
            .statusBarsPadding()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp)
            .padding(bottom = 32.dp),
    ) {
        Row(Modifier.fillMaxWidth().padding(top = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            TextButton(onClick = onCancel) { Text("Cancel", color = HomeColors.Cool, fontSize = 17.sp) }
            Spacer(Modifier.weight(1f))
            TextButton(onClick = { onSave(build()) }, enabled = canSave) {
                Text(
                    if (busy) "Saving…" else "Save",
                    color = if (canSave) HomeColors.Cool else HomeColors.Secondary,
                    fontSize = 17.sp,
                    fontWeight = FontWeight.SemiBold,
                )
            }
        }
        Text(
            if (routine == null) "New routine" else "Routine",
            fontSize = 34.sp,
            fontWeight = FontWeight.Bold,
            color = HomeColors.Label,
            modifier = Modifier.padding(start = 4.dp, bottom = 8.dp),
        )
        error?.let {
            Spacer(Modifier.height(8.dp))
            Notice(it, HomeColors.Alert)
        }

        GroupTitle("Time")
        Group {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable {
                        val time = parseClock(at) ?: LocalTime.of(7, 0)
                        TimePickerDialog(
                            context,
                            { _, hour, minute -> at = "%02d:%02d".format(Locale.ROOT, hour, minute) },
                            time.hour,
                            time.minute,
                            DateFormat.is24HourFormat(context),
                        ).show()
                    }
                    .padding(horizontal = 16.dp, vertical = 14.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text("Every day at", fontSize = 17.sp, color = HomeColors.Label, modifier = Modifier.weight(1f))
                Text(clockLabel(at), fontSize = 17.sp, color = HomeColors.Cool, fontWeight = FontWeight.SemiBold)
            }
        }

        GroupTitle("Rooms")
        Group {
            zones.forEachIndexed { index, zone ->
                if (index > 0) RowDivider()
                val step = steps[zone.serial] ?: RoomStep.Skip
                Column(Modifier.padding(horizontal = 16.dp, vertical = 10.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            nameOf(zone.serial),
                            fontSize = 17.sp,
                            color = HomeColors.Label,
                            modifier = Modifier.weight(1f),
                        )
                        Column(Modifier.widthIn(max = 190.dp)) {
                            SegmentedControl(
                                options = RoomStep.entries,
                                selected = step,
                                label = { it.label },
                                onSelect = { steps = steps + (zone.serial to it) },
                                color = { if (it == RoomStep.On) HomeColors.Heat else Color(0xFF636366) },
                            )
                        }
                    }
                    if (step == RoomStep.On) {
                        val temp = temps[zone.serial] ?: 68
                        Row(
                            Modifier
                                .fillMaxWidth()
                                .padding(top = 8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text("Set to", fontSize = 15.sp, color = HomeColors.Secondary, modifier = Modifier.weight(1f))
                            RoundButton(Icons.Rounded.Remove, "Cooler", enabled = temp > minF, size = 36.dp) {
                                temps = temps + (zone.serial to temp - 1)
                            }
                            Text(
                                setTemp(temp, unit),
                                fontSize = 20.sp,
                                fontWeight = FontWeight.SemiBold,
                                color = HomeColors.Label,
                                textAlign = TextAlign.Center,
                                modifier = Modifier.width(64.dp),
                            )
                            RoundButton(Icons.Rounded.Add, "Warmer", enabled = temp < maxF, size = 36.dp) {
                                temps = temps + (zone.serial to temp + 1)
                            }
                        }
                        Row(
                            Modifier
                                .fillMaxWidth()
                                .padding(top = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Column(Modifier.weight(1f)) {
                                Text("Warm up first", fontSize = 15.sp, color = HomeColors.Secondary)
                                Text(
                                    "Warmer for half an hour, then slowly down over 2 hours",
                                    fontSize = 13.sp,
                                    color = HomeColors.Secondary,
                                )
                            }
                            Switch(
                                checked = zone.serial in warmUps,
                                onCheckedChange = { on ->
                                    warmUps = ArrayList(if (on) warmUps + zone.serial else warmUps - zone.serial)
                                },
                                colors = SwitchDefaults.colors(
                                    checkedThumbColor = Color.White,
                                    checkedTrackColor = HomeColors.Heat,
                                    uncheckedThumbColor = Color.White,
                                    uncheckedTrackColor = HomeColors.TileRaised,
                                    uncheckedBorderColor = Color.Transparent,
                                ),
                            )
                        }
                    }
                }
            }
        }
        GroupFooter(
            "On heats or cools with the rest of the house. — leaves a room as it is. " +
                "Changes are saved for every phone.",
        )

        if (onDelete != null) {
            Spacer(Modifier.height(24.dp))
            Group {
                SettingsRow(title = "Delete routine", titleColor = HomeColors.Alert, onClick = onDelete)
            }
        }
    }
}

private val stepsSaver = Saver<Map<String, RoomStep>, ArrayList<String>>(
    save = { steps -> ArrayList(steps.map { (serial, step) -> "$serial=${step.name}" }) },
    restore = { saved ->
        saved.mapNotNull { entry ->
            val (serial, step) = entry.split("=", limit = 2).takeIf { it.size == 2 } ?: return@mapNotNull null
            RoomStep.entries.firstOrNull { it.name == step }?.let { serial to it }
        }.toMap()
    },
)

private val tempsSaver = Saver<Map<String, Int>, ArrayList<String>>(
    save = { temps -> ArrayList(temps.map { (serial, temp) -> "$serial=$temp" }) },
    restore = { saved ->
        saved.mapNotNull { entry ->
            val (serial, temp) = entry.split("=", limit = 2).takeIf { it.size == 2 } ?: return@mapNotNull null
            temp.toIntOrNull()?.let { serial to it }
        }.toMap()
    },
)

/** `2026-12-20` as this phone shows dates, e.g. Sun, Dec 20. */
internal fun dateLabel(date: String): String =
    runCatching {
        LocalDate.parse(date).format(DateTimeFormatter.ofPattern("EEE, MMM d", Locale.getDefault()))
    }.getOrDefault(date)

private fun parseClock(at: String): LocalTime? =
    runCatching { LocalTime.parse(at, DateTimeFormatter.ofPattern("H:mm")) }.getOrNull()

/** `06:00` as this phone shows times, e.g. 6:00 AM. */
private fun clockLabel(at: String): String =
    parseClock(at)?.format(DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT)) ?: at

/** "Den, Study on at 70° · Guest room off". */
private fun routineSummary(routine: HouseRoutine, nameOf: (String) -> String, unit: TempUnit): String {
    val parts = mutableListOf<String>()
    routine.rooms.filter { it.on }.groupBy { it.targetTempF to it.warmUp }.forEach { (setting, rooms) ->
        val (temp, warmUp) = setting
        val names = rooms.joinToString(", ") { nameOf(it.serial) }
        parts += (if (temp != null) "$names on at ${setTemp(temp, unit)}" else "$names on") +
            if (warmUp) " after a warm-up" else ""
    }
    routine.rooms.filter { !it.on }.takeIf { it.isNotEmpty() }?.let { rooms ->
        parts += rooms.joinToString(", ") { nameOf(it.serial) } + " off"
    }
    val summary = parts.joinToString(" · ")
    return if (routine.enabled) summary else "Off · $summary"
}
