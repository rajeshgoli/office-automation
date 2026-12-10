package com.rajesh.home.ui

import androidx.compose.foundation.background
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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Power
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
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
import com.rajesh.home.data.HousePlug

private val PlugOn = Color(0xFFFFCC00)

private fun HousePlug.status(): String = when {
    !available -> "Not responding"
    on == true -> "On"
    on == false -> "Off"
    else -> "Unknown"
}

/** A smart plug, such as a lamp: tap to open its on/off sheet. */
@Composable
fun PlugTile(plug: HousePlug, busy: Boolean, onOpen: () -> Unit) {
    val lit = plug.on == true
    Tile(modifier = Modifier.fillMaxWidth(), onClick = onOpen) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(
                modifier = Modifier
                    .size(38.dp)
                    .clip(CircleShape)
                    .background(if (lit) PlugOn else HomeColors.TileRaised),
                contentAlignment = Alignment.Center,
            ) {
                if (busy) {
                    CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp, color = Color.White)
                } else {
                    Icon(
                        Icons.Rounded.Power,
                        contentDescription = null,
                        tint = if (lit) HomeColors.LabelDark else HomeColors.Secondary,
                        modifier = Modifier.size(21.dp),
                    )
                }
            }
            Spacer(Modifier.width(12.dp))
            Column {
                Text(plug.name, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, color = HomeColors.Label)
                Text(plug.status(), fontSize = 13.sp, color = HomeColors.Secondary)
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PlugSheet(
    plug: HousePlug,
    busy: Boolean,
    error: String?,
    onSet: (Boolean) -> Unit,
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
                .padding(horizontal = 24.dp)
                .navigationBarsPadding()
                .padding(bottom = 24.dp),
        ) {
            Text(plug.name, fontSize = 22.sp, fontWeight = FontWeight.Bold)
            Text(
                when {
                    error != null -> error
                    busy -> "Sending…"
                    else -> plug.status()
                },
                fontSize = 15.sp,
                color = if (error != null) HomeColors.Alert else HomeColors.Secondary,
            )
            Spacer(Modifier.height(20.dp))
            SegmentedControl(
                options = listOf(false, true),
                // Unknown shows as off until the cloud reports.
                selected = plug.on == true,
                label = { if (it) "On" else "Off" },
                onSelect = { if (!busy && it != plug.on) onSet(it) },
                color = { if (it) PlugOn else Color(0xFF636366) },
            )
        }
    }
}
