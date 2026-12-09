package com.rajesh.home.ui

import android.app.Application
import android.util.Log
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.rajesh.home.BuildConfig
import com.rajesh.home.data.DeviceNotAuthorizedException
import com.rajesh.home.data.HouseRepository
import com.rajesh.home.data.HouseSnapshot
import com.rajesh.home.data.HouseZone
import com.rajesh.oa.core.data.SettingsRepository
import com.rajesh.oa.core.ui.update.AppUpdateController
import com.rajesh.oa.core.ui.update.UpdateBannerUiState
import com.rajesh.oa.core.update.AppUpdateRepository
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonObject

class HomeViewModel(application: Application) : AndroidViewModel(application) {
    private val settingsRepo = SettingsRepository(application)
    private val house = HouseRepository(settingsRepo)
    private val updateController = AppUpdateController(
        AppUpdateRepository(application, settingsRepo, appSlug = APP_SLUG, buildApkHash = BuildConfig.APK_HASH),
        viewModelScope,
    )

    private val _snapshot = MutableStateFlow<HouseSnapshot?>(null)
    val snapshot: StateFlow<HouseSnapshot?> = _snapshot

    /** Why the last refresh failed; cleared by the next good refresh. */
    private val _loadError = MutableStateFlow<String?>(null)
    val loadError: StateFlow<String?> = _loadError

    /**
     * Why the last command failed. Kept apart from [loadError] so the refresh
     * that follows a command doesn't wipe it; cleared by the next command or
     * a dismiss.
     */
    private val _commandError = MutableStateFlow<String?>(null)
    val commandError: StateFlow<String?> = _commandError

    private val _notEnrolled = MutableStateFlow(false)
    val notEnrolled: StateFlow<Boolean> = _notEnrolled

    private val _busyZone = MutableStateFlow<String?>(null)
    val busyZone: StateFlow<String?> = _busyZone

    private val _lockBusy = MutableStateFlow(false)
    val lockBusy: StateFlow<Boolean> = _lockBusy

    val updateBannerState: StateFlow<UpdateBannerUiState> = updateController.state

    init {
        updateController.refresh()
    }

    /** Refreshes every [POLL_MS] for as long as the caller (the visible screen) runs it. */
    suspend fun pollWhileVisible() {
        while (true) {
            refresh()
            delay(POLL_MS)
        }
    }

    fun refreshNow() {
        viewModelScope.launch { refresh() }
    }

    private suspend fun refresh() {
        runCatching { house.snapshot() }
            .onSuccess {
                _snapshot.value = it
                _loadError.value = null
                _notEnrolled.value = false
            }
            .onFailure { e ->
                Log.w(TAG, "House refresh failed", e)
                _notEnrolled.value = e is DeviceNotAuthorizedException
                _loadError.value = e.message ?: e::class.java.simpleName
            }
    }

    fun setZoneMode(zone: HouseZone, mode: String, setpointC: Double? = null) =
        zoneCommand(zone) { house.setZoneMode(zone.serial, mode, setpointC) }

    fun updateZoneSettings(zone: HouseZone, update: JsonObject) =
        zoneCommand(zone) { house.updateZoneSettings(zone.serial, update) }

    fun resumeZone(zone: HouseZone) = zoneCommand(zone) { house.resumeZone(zone.serial) }

    private fun zoneCommand(zone: HouseZone, action: suspend () -> Unit) {
        if (_busyZone.value != null) return
        _busyZone.value = zone.serial
        _commandError.value = null
        viewModelScope.launch {
            runCatching { action() }
                .onFailure { e -> _commandError.value = "${zone.name}: ${e.message}" }
            _busyZone.value = null
            refresh()
        }
    }

    fun setDoorLock(unlock: Boolean) {
        if (_lockBusy.value) return
        _lockBusy.value = true
        _commandError.value = null
        viewModelScope.launch {
            runCatching { house.setDoorLock(unlock) }
                .onFailure { e -> _commandError.value = "Front door: ${e.message}" }
            _lockBusy.value = false
            refresh()
        }
    }

    fun renameSensor(mac: String, name: String) {
        _commandError.value = null
        viewModelScope.launch {
            runCatching { house.renameSensor(mac, name.trim()) }
                .onFailure { e -> _commandError.value = "Rename failed: ${e.message}" }
            refresh()
        }
    }

    fun dismissCommandError() {
        _commandError.value = null
    }

    fun dismissUpdateBanner() = updateController.dismiss()

    fun installUpdate() = updateController.install()

    fun clearUpdateError() = updateController.clearError()

    private companion object {
        const val TAG = "HomeVM"
        const val APP_SLUG = "home"
        const val POLL_MS = 10_000L
    }
}
