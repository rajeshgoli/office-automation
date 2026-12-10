package com.rajesh.home.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Remove
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.viewmodel.compose.viewModel
import com.rajesh.home.BuildConfig
import com.rajesh.home.data.HomePreferences
import com.rajesh.home.data.HouseZone
import com.rajesh.home.data.NotifyCategory
import com.rajesh.home.data.QuickOn
import com.rajesh.home.data.RoomMode
import com.rajesh.home.data.TempUnit

/** This phone's settings: units, room names, one-tap settings and pairing. */
@Composable
fun SettingsScreen(
    onBack: () -> Unit,
    onPair: () -> Unit,
    onOpenRoutines: () -> Unit,
    viewModel: HomeViewModel = viewModel(),
) {
    BackHandler(onBack = onBack)
    val snapshot by viewModel.snapshot.collectAsState()
    val notEnrolled by viewModel.notEnrolled.collectAsState()
    val unit by viewModel.unit.collectAsState()
    val roomNames by viewModel.roomNames.collectAsState()
    val quickOn by viewModel.quickOn.collectAsState()
    val notifyOff by viewModel.notifyOff.collectAsState()
    var editingSerial by rememberSaveable { mutableStateOf<String?>(null) }

    val zones = snapshot?.zones.orEmpty()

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
            "Settings",
            fontSize = 34.sp,
            fontWeight = FontWeight.Bold,
            color = HomeColors.Label,
            modifier = Modifier.padding(start = 4.dp, bottom = 8.dp),
        )

        GroupTitle("Temperature")
        Group {
            Box(Modifier.padding(12.dp)) {
                SegmentedControl(
                    options = TempUnit.entries,
                    selected = unit,
                    label = { if (it == TempUnit.F) "Fahrenheit" else "Celsius" },
                    onSelect = viewModel::setUnit,
                    color = { HomeColors.Cool },
                )
            }
        }

        if (zones.isNotEmpty()) {
            GroupTitle("Rooms")
            Group {
                zones.forEachIndexed { index, zone ->
                    if (index > 0) RowDivider()
                    val preset = quickOn[zone.serial] ?: viewModel.quickOnFor(zone)
                    SettingsRow(
                        title = roomNames[zone.serial] ?: zone.name,
                        subtitle = "One tap: on at ${setTemp(preset.targetTempF, unit)}",
                        onClick = { editingSerial = zone.serial },
                    )
                }
            }
            GroupFooter(
                "Names and one-tap settings are only on this phone. Tap a room's icon on the home screen " +
                    "to turn it on or off.",
            )
        }

        GroupTitle("House")
        Group {
            val count = snapshot?.routines?.size ?: 0
            val pausedUntil = snapshot?.routinesPausedUntil
            SettingsRow(
                title = "Routines",
                subtitle = when {
                    snapshot?.routinesPaused == true && pausedUntil != null -> "Paused until ${dateLabel(pausedUntil)}"
                    snapshot?.routinesPaused == true -> "Paused"
                    else -> when (count) {
                        0 -> "Set rooms at times of day"
                        1 -> "1 routine, every day"
                        else -> "$count routines, every day"
                    }
                },
                onClick = onOpenRoutines,
            )
        }

        GroupTitle("Notifications")
        Group {
            NotifyCategory.entries.forEachIndexed { index, category ->
                if (index > 0) RowDivider()
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f)) {
                        Text(category.label, fontSize = 17.sp, color = HomeColors.Label)
                        Text(category.detail, fontSize = 14.sp, color = HomeColors.Secondary)
                    }
                    Switch(
                        checked = category !in notifyOff,
                        onCheckedChange = { on -> viewModel.setNotify(category, on) },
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
        }
        GroupFooter("Checked about every 15 minutes, even with the app closed. Only on this phone.")

        GroupTitle("This phone")
        Group {
            val connected = snapshot != null && !notEnrolled
            Row(
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 14.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(
                    Modifier
                        .size(9.dp)
                        .clip(CircleShape)
                        .background(if (connected) HomeColors.Locked else HomeColors.Heat),
                )
                Spacer(Modifier.width(10.dp))
                Text(
                    if (connected) "Connected to home" else "Not connected",
                    fontSize = 17.sp,
                    color = HomeColors.Label,
                    modifier = Modifier.weight(1f),
                )
            }
            RowDivider()
            SettingsRow(title = "Pair this phone again", titleColor = HomeColors.Cool, onClick = onPair)
            RowDivider()
            Row(Modifier.padding(horizontal = 16.dp, vertical = 14.dp)) {
                Text("Version", fontSize = 17.sp, color = HomeColors.Label, modifier = Modifier.weight(1f))
                Text(BuildConfig.VERSION_NAME, fontSize = 17.sp, color = HomeColors.Secondary)
            }
        }
    }

    val editing = zones.firstOrNull { it.serial == editingSerial }
    val house = snapshot
    if (editing != null && house != null) {
        RoomSettingsSheet(
            zone = editing,
            customName = roomNames[editing.serial].orEmpty(),
            quickOn = quickOn[editing.serial] ?: viewModel.quickOnFor(editing),
            unit = unit,
            minTargetF = house.minTargetTempF,
            maxTargetF = house.maxTargetTempF,
            onName = { viewModel.setRoomName(editing, it) },
            onQuickOn = { viewModel.setQuickOn(editing, it) },
            onDismiss = { editingSerial = null },
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun RoomSettingsSheet(
    zone: HouseZone,
    customName: String,
    quickOn: QuickOn,
    unit: TempUnit,
    minTargetF: Int,
    maxTargetF: Int,
    onName: (String) -> Unit,
    onQuickOn: (QuickOn) -> Unit,
    onDismiss: () -> Unit,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var name by remember(zone.serial) { mutableStateOf(customName) }
    val close = {
        onName(name)
        onDismiss()
    }
    ModalBottomSheet(
        onDismissRequest = close,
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
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    name.ifBlank { zone.name },
                    fontSize = 22.sp,
                    fontWeight = FontWeight.Bold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                TextButton(onClick = close) {
                    Text("Done", color = HomeColors.Cool, fontWeight = FontWeight.SemiBold, fontSize = 17.sp)
                }
            }

            Spacer(Modifier.height(16.dp))
            SheetLabel("Name")
            OutlinedTextField(
                value = name,
                onValueChange = { name = it.take(HomePreferences.MAX_NAME_LENGTH) },
                placeholder = { Text(zone.name, color = HomeColors.Secondary) },
                singleLine = true,
                keyboardOptions = KeyboardOptions(
                    capitalization = KeyboardCapitalization.Words,
                    imeAction = ImeAction.Done,
                ),
                shape = RoundedCornerShape(12.dp),
                colors = OutlinedTextFieldDefaults.colors(
                    focusedBorderColor = HomeColors.Cool,
                    unfocusedBorderColor = HomeColors.Separator,
                    cursorColor = HomeColors.Cool,
                    focusedTextColor = HomeColors.Label,
                    unfocusedTextColor = HomeColors.Label,
                ),
                modifier = Modifier.fillMaxWidth(),
            )
            Text(
                "Leave it empty to use the heat pump's name.",
                fontSize = 13.sp,
                color = HomeColors.Secondary,
                modifier = Modifier.padding(top = 6.dp, start = 4.dp),
            )

            Spacer(Modifier.height(24.dp))
            SheetLabel("One tap turns it on at")
            Spacer(Modifier.height(8.dp))
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.Center,
                modifier = Modifier.fillMaxWidth(),
            ) {
                RoundButton(
                    Icons.Rounded.Remove,
                    "Cooler",
                    enabled = quickOn.targetTempF > minTargetF,
                    size = 48.dp,
                ) { onQuickOn(quickOn.copy(targetTempF = quickOn.targetTempF - 1)) }
                Text(
                    setTemp(quickOn.targetTempF, unit),
                    fontSize = 40.sp,
                    fontWeight = FontWeight.Medium,
                    color = modeColor(quickOn.roomMode),
                    textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                    modifier = Modifier.width(140.dp),
                )
                RoundButton(
                    Icons.Rounded.Add,
                    "Warmer",
                    enabled = quickOn.targetTempF < maxTargetF,
                    size = 48.dp,
                ) { onQuickOn(quickOn.copy(targetTempF = quickOn.targetTempF + 1)) }
            }
        }
    }
}

@Composable
private fun SheetLabel(text: String) {
    Text(
        text.uppercase(),
        fontSize = 12.sp,
        letterSpacing = 1.sp,
        color = HomeColors.Secondary,
        modifier = Modifier.padding(start = 4.dp, bottom = 8.dp),
    )
}

@Composable
internal fun GroupTitle(text: String) {
    Text(
        text.uppercase(),
        fontSize = 13.sp,
        letterSpacing = 0.5.sp,
        color = HomeColors.Secondary,
        modifier = Modifier.padding(start = 16.dp, top = 24.dp, bottom = 8.dp),
    )
}

@Composable
internal fun GroupFooter(text: String) {
    Text(
        text,
        fontSize = 13.sp,
        color = HomeColors.Secondary,
        modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 8.dp),
    )
}

@Composable
internal fun Group(content: @Composable ColumnScope.() -> Unit) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(HomeColors.Tile),
        content = content,
    )
}

@Composable
internal fun RowDivider() {
    HorizontalDivider(color = HomeColors.Separator, modifier = Modifier.padding(start = 16.dp))
}

@Composable
internal fun SettingsRow(
    title: String,
    subtitle: String? = null,
    titleColor: Color = HomeColors.Label,
    onClick: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(title, fontSize = 17.sp, color = titleColor, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (subtitle != null) {
                Text(subtitle, fontSize = 14.sp, color = HomeColors.Secondary)
            }
        }
        Icon(
            Icons.AutoMirrored.Rounded.KeyboardArrowRight,
            contentDescription = null,
            tint = HomeColors.Secondary,
        )
    }
}
