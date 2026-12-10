package com.rajesh.home

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.runtime.CompositionLocalProvider
import androidx.lifecycle.viewmodel.compose.viewModel
import com.rajesh.home.background.HomeSyncWorker
import com.rajesh.home.ui.HomeScreen
import com.rajesh.home.ui.HomeViewModel
import com.rajesh.home.ui.LocalTempUnit
import com.rajesh.home.ui.PairScreen
import com.rajesh.home.ui.RoutinesScreen
import com.rajesh.home.ui.SettingsScreen
import com.rajesh.oa.core.data.SettingsRepository
import com.rajesh.oa.core.ui.theme.Background
import com.rajesh.oa.core.ui.theme.OaTheme

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        HomeSyncWorker.schedule(this)
        // Light status and navigation bar icons on the app's dark background.
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
        )
        setContent {
            OaTheme {
                Box(
                    Modifier
                        .fillMaxSize()
                        .background(Background)
                        .navigationBarsPadding(),
                ) {
                    HomeApp()
                }
            }
        }
    }
}

/** Pairing until this phone holds a device certificate, then the house. */
@Composable
private fun HomeApp() {
    val context = LocalContext.current
    val settingsRepo = remember { SettingsRepository(context) }
    val homeViewModel: HomeViewModel = viewModel()
    val unit by homeViewModel.unit.collectAsState()
    var cleanupComplete by remember { mutableStateOf(false) }
    val isAuthenticated by settingsRepo.isAuthenticated.collectAsState(initial = null)
    var screen by rememberSaveable { mutableStateOf(Screen.Home) }

    LaunchedEffect(Unit) {
        settingsRepo.clearLegacyAuthAndInvalidDeviceCredentialIfNeeded()
        cleanupComplete = true
    }

    if (!cleanupComplete) return
    val authenticated = isAuthenticated ?: return

    CompositionLocalProvider(LocalTempUnit provides unit) {
        when {
            !authenticated -> PairScreen(onPaired = { screen = Screen.Home }, onBack = null)
            screen == Screen.Settings -> SettingsScreen(
                onBack = { screen = Screen.Home },
                onPair = { screen = Screen.Pair },
                onOpenRoutines = { screen = Screen.Routines },
            )
            screen == Screen.Routines -> RoutinesScreen(onBack = { screen = Screen.Settings })
            screen == Screen.Pair -> PairScreen(
                onPaired = { screen = Screen.Home },
                onBack = { screen = Screen.Settings },
            )
            else -> HomeScreen(onOpenSettings = { screen = Screen.Settings })
        }
    }
}

private enum class Screen { Home, Settings, Pair, Routines }
