package com.rajesh.home

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.statusBarsPadding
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
import com.rajesh.home.ui.HomeScreen
import com.rajesh.oa.core.data.SettingsRepository
import com.rajesh.oa.core.ui.enroll.EnrollScreen
import com.rajesh.oa.core.ui.theme.Background
import com.rajesh.oa.core.ui.theme.OaTheme

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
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

/** Enrollment until this phone holds a device certificate, then the house. */
@Composable
private fun HomeApp() {
    val context = LocalContext.current
    val settingsRepo = remember { SettingsRepository(context) }
    var cleanupComplete by remember { mutableStateOf(false) }
    val isAuthenticated by settingsRepo.isAuthenticated.collectAsState(initial = null)
    var showEnrollment by rememberSaveable { mutableStateOf(false) }

    LaunchedEffect(Unit) {
        settingsRepo.clearLegacyAuthAndInvalidDeviceCredentialIfNeeded()
        cleanupComplete = true
    }

    if (!cleanupComplete) return
    val authenticated = isAuthenticated ?: return

    if (!authenticated || showEnrollment) {
        Box(Modifier.statusBarsPadding()) {
            EnrollScreen(
                title = "Home",
                onNavigateToDashboard = { showEnrollment = false },
            )
        }
    } else {
        HomeScreen(onOpenEnrollment = { showEnrollment = true })
    }
}
