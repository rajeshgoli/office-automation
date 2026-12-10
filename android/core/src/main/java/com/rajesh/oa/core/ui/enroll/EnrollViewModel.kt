package com.rajesh.oa.core.ui.enroll

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.rajesh.oa.core.data.DeviceEnrollmentRepository
import com.rajesh.oa.core.data.SettingsRepository
import com.rajesh.oa.core.CoreDefaults
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

data class EnrollUiState(
    val serverUrl: String = CoreDefaults.SERVER_URL,
    val isLoggedIn: Boolean = false,
    val hasDeviceCredential: Boolean = false,
    val deviceCertificateAlias: String = "",
    val pairingUrl: String = CoreDefaults.DEVICE_PAIRING_URL,
    val pairingCode: String = "",
    val enrolling: Boolean = false,
    val error: String? = null,
    val enrollmentStatus: String? = null,
)

class EnrollViewModel(application: Application) : AndroidViewModel(application) {
    private val settingsRepo = SettingsRepository(application)
    private val deviceEnrollmentRepository = DeviceEnrollmentRepository(settingsRepo)

    private val _uiState = MutableStateFlow(EnrollUiState())
    val uiState: StateFlow<EnrollUiState> = _uiState

    init {
        viewModelScope.launch {
            settingsRepo.clearLegacyAuthAndInvalidDeviceCredentialIfNeeded()
            val hasDeviceCredential = settingsRepo.hasDeviceCredential.first()
            _uiState.value = _uiState.value.copy(
                serverUrl = settingsRepo.serverUrl.first(),
                hasDeviceCredential = hasDeviceCredential,
                isLoggedIn = hasDeviceCredential,
                deviceCertificateAlias = settingsRepo.deviceCertificateAlias.first(),
                pairingUrl = CoreDefaults.DEVICE_PAIRING_URL,
            )
        }
    }

    fun updateServerUrl(url: String) {
        _uiState.value = _uiState.value.copy(serverUrl = url, error = null)
    }

    fun updatePairingUrl(url: String) {
        _uiState.value = _uiState.value.copy(pairingUrl = url, error = null, enrollmentStatus = null)
    }

    fun updatePairingCode(code: String) {
        _uiState.value = _uiState.value.copy(pairingCode = code.uppercase(), error = null, enrollmentStatus = null)
    }

    fun saveServerUrl() {
        viewModelScope.launch {
            try {
                settingsRepo.saveServerUrl(_uiState.value.serverUrl)
                _uiState.value = _uiState.value.copy(error = null)
            } catch (e: Exception) {
                _uiState.value = _uiState.value.copy(error = e.message)
            }
        }
    }

    fun enrollDevice() {
        val state = _uiState.value
        if (state.pairingUrl.isBlank() || state.pairingCode.isBlank()) {
            _uiState.value = state.copy(error = "Enter a pairing URL and code first.")
            return
        }

        _uiState.value = state.copy(enrolling = true, error = null, enrollmentStatus = null)
        viewModelScope.launch {
            try {
                settingsRepo.saveServerUrl(state.serverUrl)
                val result = deviceEnrollmentRepository.enrollDevice(
                    pairingUrl = state.pairingUrl,
                    pairingCode = state.pairingCode,
                    deviceName = "Android ${android.os.Build.MODEL}".trim(),
                )
                _uiState.value = _uiState.value.copy(
                    enrolling = false,
                    deviceCertificateAlias = result.alias,
                    hasDeviceCredential = true,
                    isLoggedIn = true,
                    enrollmentStatus = "Device enrolled as ${result.deviceName}.",
                    error = null,
                )
            } catch (e: Exception) {
                _uiState.value = _uiState.value.copy(
                    enrolling = false,
                    error = "Device enrollment failed: ${e.message}",
                )
            }
        }
    }
}
