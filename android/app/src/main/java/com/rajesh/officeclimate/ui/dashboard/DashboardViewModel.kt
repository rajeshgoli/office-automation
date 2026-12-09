package com.rajesh.officeclimate.ui.dashboard

import android.app.Application
import android.util.Log
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.rajesh.officeclimate.data.model.AppNotification
import com.rajesh.officeclimate.data.model.ApiStatus
import com.rajesh.officeclimate.data.model.TemperatureBands
import com.rajesh.oa.core.data.SettingsRepository
import com.rajesh.oa.core.ui.update.AppUpdateController
import com.rajesh.oa.core.ui.update.UpdateBannerUiState
import com.rajesh.oa.core.update.AppUpdateRepository
import com.rajesh.officeclimate.BuildConfig
import com.rajesh.officeclimate.data.repository.ClimateRepository
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.launch

data class AppNotificationBannerUiState(
    val notification: AppNotification? = null,
)

class DashboardViewModel(application: Application) : AndroidViewModel(application) {
    private val settingsRepo = SettingsRepository(application)
    private val updateController = AppUpdateController(
        AppUpdateRepository(application, settingsRepo, appSlug = "office-climate", buildApkHash = BuildConfig.APK_HASH),
        viewModelScope,
    )

    val climateRepo = ClimateRepository(settingsRepo, viewModelScope)

    val status: StateFlow<ApiStatus?> = climateRepo.status
    val apiConnected: StateFlow<Boolean> = climateRepo.apiConnected
    val wsConnected: StateFlow<Boolean> = climateRepo.wsConnected
    val error: StateFlow<String?> = climateRepo.error
    val authExpired: StateFlow<Boolean> = climateRepo.authExpired

    private val _controlLoading = MutableStateFlow<String?>(null)
    val controlLoading: StateFlow<String?> = _controlLoading

    private val _bandUpdateInFlight = MutableStateFlow(false)
    val bandUpdateInFlight: StateFlow<Boolean> = _bandUpdateInFlight

    private val _controlError = MutableStateFlow<String?>(null)
    val controlError: StateFlow<String?> = _controlError

    val updateBannerState: StateFlow<UpdateBannerUiState> = updateController.state

    private val _appNotificationBannerState = MutableStateFlow(AppNotificationBannerUiState())
    val appNotificationBannerState: StateFlow<AppNotificationBannerUiState> = _appNotificationBannerState

    init {
        climateRepo.start()
        updateController.refresh()
        observeAppNotifications()
    }

    fun clearControlError() {
        _controlError.value = null
    }

    fun setErvSpeed(speed: String) {
        _controlLoading.value = "erv_$speed"
        viewModelScope.launch {
            climateRepo.setErvSpeed(speed)
                .onFailure { e ->
                    Log.e("DashboardVM", "ERV control failed", e)
                    _controlError.value = "ERV command failed: ${e.message}"
                }
            _controlLoading.value = null
        }
    }

    fun setHvacMode(mode: String, setpointF: Int? = null) {
        _controlLoading.value = "hvac_$mode"
        viewModelScope.launch {
            climateRepo.setHvacMode(mode, setpointF)
                .onFailure { e ->
                    Log.e("DashboardVM", "HVAC control failed", e)
                    _controlError.value = "HVAC command failed: ${e.message}"
                }
            _controlLoading.value = null
        }
    }

    fun setPresence(state: String) {
        _controlLoading.value = "presence"
        viewModelScope.launch {
            climateRepo.setPresence(state)
                .onFailure { e ->
                    Log.e("DashboardVM", "Presence control failed", e)
                    _controlError.value = "Presence command failed: ${e.message}"
                }
            _controlLoading.value = null
        }
    }

    fun setBlinds(command: String) {
        _controlLoading.value = "blinds_$command"
        viewModelScope.launch {
            climateRepo.setBlinds(command)
                .onFailure { e ->
                    Log.e("DashboardVM", "Blinds control failed", e)
                    _controlError.value = "Blinds command failed: ${e.message}"
                }
            _controlLoading.value = null
        }
    }

    fun updateTemperatureBand(band: String, action: String, delta: Int) {
        if (_bandUpdateInFlight.value) return

        val currentBands = status.value?.hvac?.temperatureBands ?: return
        val nextBands = adjustTemperatureBands(currentBands, band, action, delta)
        _bandUpdateInFlight.value = true
        viewModelScope.launch {
            climateRepo.setTemperatureBands(nextBands)
                .onFailure { e ->
                    Log.e("DashboardVM", "Temperature band update failed", e)
                    _controlError.value = "Band update failed: ${e.message}"
                }
            _bandUpdateInFlight.value = false
        }
    }

    fun resetTemperatureBands() {
        if (_bandUpdateInFlight.value) return

        val defaults = status.value?.hvac?.temperatureBandDefaults ?: return
        _bandUpdateInFlight.value = true
        viewModelScope.launch {
            climateRepo.setTemperatureBands(defaults)
                .onFailure { e ->
                    Log.e("DashboardVM", "Temperature band reset failed", e)
                    _controlError.value = "Band reset failed: ${e.message}"
                }
            _bandUpdateInFlight.value = false
        }
    }

    fun dismissUpdateBanner() = updateController.dismiss()

    fun installUpdate() = updateController.install()

    fun clearUpdateError() = updateController.clearError()

    fun dismissAppNotificationBanner() {
        val notification = _appNotificationBannerState.value.notification ?: return
        viewModelScope.launch {
            settingsRepo.dismissAppNotification(notification.id)
            _appNotificationBannerState.value = AppNotificationBannerUiState()
        }
    }

    private fun observeAppNotifications() {
        viewModelScope.launch {
            combine(status, settingsRepo.dismissedAppNotificationIds) { currentStatus, dismissedIds ->
                currentStatus
                    ?.notifications
                    ?.firstOrNull { notification ->
                        notification.active && notification.id !in dismissedIds
                    }
            }.collect { notification ->
                _appNotificationBannerState.value = AppNotificationBannerUiState(notification = notification)
            }
        }
    }

    override fun onCleared() {
        super.onCleared()
        climateRepo.stop()
    }

    private fun adjustTemperatureBands(
        bands: TemperatureBands,
        band: String,
        action: String,
        delta: Int,
    ): TemperatureBands = when (band) {
        "heat" -> adjustBand(bands.heatOnTempF, bands.heatOffTempF, action, delta, 45..85, 46..90)
            .let { (low, high) -> bands.copy(heatOnTempF = low, heatOffTempF = high) }
        "away" -> adjustBand(bands.awayHeatOnTempF, bands.awayHeatOffTempF, action, delta, 45..85, 46..90)
            .let { (low, high) -> bands.copy(awayHeatOnTempF = low, awayHeatOffTempF = high) }
        else -> adjustBand(bands.coolOffTempF, bands.coolOnTempF, action, delta, 55..95, 56..100)
            .let { (low, high) -> bands.copy(coolOffTempF = low, coolOnTempF = high) }
    }

    private fun adjustBand(
        lowStart: Int,
        highStart: Int,
        action: String,
        delta: Int,
        lowRange: IntRange,
        highRange: IntRange,
    ): Pair<Int, Int> {
        var low = lowStart
        var high = highStart
        if (action == "shift") {
            low += delta
            high += delta
        } else {
            low -= delta
            high += delta
        }
        low = low.coerceIn(lowRange)
        high = high.coerceIn(highRange)
        if (high <= low) {
            high = (low + 1).coerceIn(highRange)
            low = (high - 1).coerceIn(lowRange)
        }
        return low to high
    }
}
