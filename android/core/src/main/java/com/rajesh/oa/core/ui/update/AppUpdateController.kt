package com.rajesh.oa.core.ui.update

import android.util.Log
import com.rajesh.oa.core.update.AppUpdateRepository
import com.rajesh.oa.core.update.AvailableAppUpdate
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

data class UpdateBannerUiState(
    val update: AvailableAppUpdate? = null,
    val installing: Boolean = false,
    val error: String? = null,
)

/** Update-banner state for a screen: check, dismiss, download and install. */
class AppUpdateController(
    private val updateRepo: AppUpdateRepository,
    private val scope: CoroutineScope,
) {
    private val _state = MutableStateFlow(UpdateBannerUiState())
    val state: StateFlow<UpdateBannerUiState> = _state

    fun refresh() {
        scope.launch {
            runCatching { updateRepo.getAvailableUpdate() }
                .onSuccess { update -> _state.value = UpdateBannerUiState(update = update) }
                .onFailure { e ->
                    Log.w(TAG, "Update check failed", e)
                    _state.value = UpdateBannerUiState()
                }
        }
    }

    fun dismiss() {
        val update = _state.value.update ?: return
        scope.launch {
            updateRepo.dismissUpdate(update.artifactHash)
            _state.value = _state.value.copy(update = null)
        }
    }

    fun install() {
        val update = _state.value.update ?: return
        if (_state.value.installing) return

        _state.value = _state.value.copy(installing = true, error = null)
        scope.launch {
            runCatching {
                val apkFile = updateRepo.downloadUpdate(update)
                updateRepo.launchInstaller(apkFile)
            }.onFailure { e ->
                Log.e(TAG, "Update install failed", e)
                _state.value = _state.value.copy(
                    installing = false,
                    error = "Update failed: ${e.message}",
                )
                return@launch
            }
            _state.value = _state.value.copy(installing = false)
        }
    }

    fun clearError() {
        _state.value = _state.value.copy(error = null)
    }

    private companion object {
        const val TAG = "AppUpdate"
    }
}
