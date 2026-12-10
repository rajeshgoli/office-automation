package com.rajesh.home.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.viewmodel.compose.viewModel
import com.rajesh.oa.core.ui.enroll.EnrollViewModel

/**
 * Pairing, reduced to one code. The server and pairing addresses keep their
 * defaults; a long press on the title shows them for the rare case they
 * need changing.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun PairScreen(
    onPaired: () -> Unit,
    onBack: (() -> Unit)?,
    viewModel: EnrollViewModel = viewModel(),
) {
    if (onBack != null) BackHandler(onBack = onBack)
    val state by viewModel.uiState.collectAsState()
    var showAddresses by remember { mutableStateOf(false) }
    // Leave only when a pairing started on this screen finishes, not because
    // the phone was already paired when the screen opened.
    var started by remember { mutableStateOf(false) }

    LaunchedEffect(state.enrolling, state.error) {
        if (state.enrolling) started = true
        if (started && !state.enrolling && state.error == null && state.hasDeviceCredential) {
            started = false
            onPaired()
        }
    }

    val fieldColors = OutlinedTextFieldDefaults.colors(
        focusedBorderColor = HomeColors.Cool,
        unfocusedBorderColor = HomeColors.Separator,
        cursorColor = HomeColors.Cool,
        focusedTextColor = HomeColors.Label,
        unfocusedTextColor = HomeColors.Label,
        focusedLabelColor = HomeColors.Cool,
        unfocusedLabelColor = HomeColors.Secondary,
    )

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(Brush.verticalGradient(0f to HomeColors.BackgroundTop, 0.5f to HomeColors.Background))
            .statusBarsPadding()
            .imePadding(),
    ) {
        if (onBack != null) {
            IconButton(onClick = onBack, modifier = Modifier.padding(start = 16.dp, top = 4.dp)) {
                Icon(Icons.AutoMirrored.Rounded.ArrowBack, contentDescription = "Back", tint = HomeColors.Label)
            }
        }
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 32.dp, vertical = 48.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
        ) {
            Box(
                modifier = Modifier
                    .size(88.dp)
                    .clip(RoundedCornerShape(24.dp))
                    .background(Brush.linearGradient(listOf(Color(0xFF1E1B4B), Color(0xFF0F766E)))),
                contentAlignment = Alignment.Center,
            ) {
                Icon(Icons.Rounded.Home, contentDescription = null, tint = Color.White, modifier = Modifier.size(52.dp))
            }
            Spacer(Modifier.height(24.dp))
            Text(
                "Connect this phone",
                fontSize = 28.sp,
                fontWeight = FontWeight.Bold,
                color = HomeColors.Label,
                modifier = Modifier.combinedClickable(onClick = {}, onLongClick = { showAddresses = !showAddresses }),
            )
            Spacer(Modifier.height(8.dp))
            Text(
                "Join the home Wi-Fi, then enter the pairing code.",
                fontSize = 16.sp,
                color = HomeColors.Secondary,
                textAlign = TextAlign.Center,
            )

            Spacer(Modifier.height(32.dp))
            OutlinedTextField(
                value = state.pairingCode,
                onValueChange = { viewModel.updatePairingCode(it.filter(Char::isLetterOrDigit).take(8)) },
                placeholder = {
                    Text(
                        "ABC123",
                        color = HomeColors.Secondary.copy(alpha = 0.5f),
                        modifier = Modifier.fillMaxWidth(),
                        textAlign = TextAlign.Center,
                        fontSize = 28.sp,
                        letterSpacing = 6.sp,
                    )
                },
                singleLine = true,
                textStyle = TextStyle(
                    fontSize = 28.sp,
                    letterSpacing = 6.sp,
                    textAlign = TextAlign.Center,
                    fontWeight = FontWeight.Medium,
                ),
                keyboardOptions = KeyboardOptions(
                    capitalization = KeyboardCapitalization.Characters,
                    autoCorrectEnabled = false,
                    imeAction = ImeAction.Go,
                ),
                keyboardActions = KeyboardActions(onGo = { viewModel.enrollDevice() }),
                shape = RoundedCornerShape(16.dp),
                colors = fieldColors,
                modifier = Modifier.fillMaxWidth(),
            )

            if (showAddresses) {
                Spacer(Modifier.height(16.dp))
                OutlinedTextField(
                    value = state.serverUrl,
                    onValueChange = viewModel::updateServerUrl,
                    label = { Text("Server address") },
                    singleLine = true,
                    shape = RoundedCornerShape(12.dp),
                    colors = fieldColors,
                    modifier = Modifier.fillMaxWidth(),
                )
                Spacer(Modifier.height(8.dp))
                OutlinedTextField(
                    value = state.pairingUrl,
                    onValueChange = viewModel::updatePairingUrl,
                    label = { Text("Pairing address") },
                    singleLine = true,
                    shape = RoundedCornerShape(12.dp),
                    colors = fieldColors,
                    modifier = Modifier.fillMaxWidth(),
                )
            }

            Spacer(Modifier.height(24.dp))
            Button(
                onClick = viewModel::enrollDevice,
                enabled = !state.enrolling && state.pairingCode.length >= 4,
                shape = RoundedCornerShape(14.dp),
                colors = ButtonDefaults.buttonColors(
                    containerColor = HomeColors.Label,
                    contentColor = HomeColors.LabelDark,
                    disabledContainerColor = HomeColors.TileRaised,
                    disabledContentColor = HomeColors.Secondary,
                ),
                modifier = Modifier
                    .fillMaxWidth()
                    .height(52.dp),
            ) {
                if (state.enrolling) {
                    CircularProgressIndicator(
                        modifier = Modifier.size(22.dp),
                        strokeWidth = 2.dp,
                        color = HomeColors.LabelDark,
                    )
                } else {
                    Text("Connect", fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
                }
            }

            state.error?.let { detail ->
                Spacer(Modifier.height(16.dp))
                Text(
                    "Couldn't connect. Check that this phone is on the home Wi-Fi and the code is new.",
                    fontSize = 15.sp,
                    color = HomeColors.Alert,
                    textAlign = TextAlign.Center,
                )
                Spacer(Modifier.height(6.dp))
                Text(detail, fontSize = 12.sp, color = HomeColors.Secondary, textAlign = TextAlign.Center)
            }
        }
    }
}
