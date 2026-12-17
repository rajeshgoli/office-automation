package com.rajesh.home.ui

import android.app.Application
import android.util.Log
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.rajesh.home.BuildConfig
import com.rajesh.home.background.HomeSync
import com.rajesh.home.data.HouseRoutine
import com.rajesh.home.data.HouseScene
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.first
import com.rajesh.home.data.NightlightState
import com.rajesh.home.data.HatchRest
import com.rajesh.home.data.NotANightlightException
import com.rajesh.home.data.NightlightNotFoundException
import com.rajesh.home.data.NearbyDevice
import com.rajesh.home.data.NotifyCategory
import com.rajesh.home.data.ZoneHistory
import com.rajesh.home.data.DeviceNotAuthorizedException
import com.rajesh.home.data.GarageConfirmNeededException
import com.rajesh.home.data.HomePreferences
import com.rajesh.home.data.HouseRepository
import com.rajesh.home.data.HouseSnapshot
import com.rajesh.home.data.HouseZone
import com.rajesh.home.data.QuickOn
import com.rajesh.home.data.RoomMode
import com.rajesh.home.data.TempUnit
import com.rajesh.oa.core.data.SettingsRepository
import com.rajesh.oa.core.ui.update.AppUpdateController
import com.rajesh.oa.core.ui.update.UpdateBannerUiState
import com.rajesh.oa.core.update.AppUpdateRepository
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** A room change the server hasn't confirmed yet, shown straight away. */
data class PendingRoom(val mode: RoomMode? = null, val targetTempF: Int? = null)

class HomeViewModel(application: Application) : AndroidViewModel(application) {
    private val settingsRepo = SettingsRepository(application)
    private val house = HouseRepository(settingsRepo)
    private val prefs = HomePreferences(application)

    val unit: StateFlow<TempUnit> =
        prefs.unit.stateIn(viewModelScope, SharingStarted.Eagerly, TempUnit.F)

    /** This phone's own names for rooms, keyed by zone serial. */
    val roomNames: StateFlow<Map<String, String>> =
        prefs.roomNames.stateIn(viewModelScope, SharingStarted.Eagerly, emptyMap())

    /** What tapping a room's icon turns it on to, keyed by zone serial. */
    val quickOn: StateFlow<Map<String, QuickOn>> =
        prefs.quickOn.stateIn(viewModelScope, SharingStarted.Eagerly, emptyMap())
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

    /** Keyed by zone serial. */
    private val _pending = MutableStateFlow<Map<String, PendingRoom>>(emptyMap())
    val pending: StateFlow<Map<String, PendingRoom>> = _pending
    private val targetJobs = mutableMapOf<String, Job>()

    private val _lockSending = MutableStateFlow<Boolean?>(null)
    /** The state a front door command on its way asks for: true locks; null when none is. */
    val lockSending: StateFlow<Boolean?> = _lockSending

    private val _garageBusy = MutableStateFlow(false)
    val garageBusy: StateFlow<Boolean> = _garageBusy
    private val _garageConfirm = MutableStateFlow<GarageCommand?>(null)
    /** A command the server says lowers the door, waiting for the user to confirm it. */
    val garageConfirm: StateFlow<GarageCommand?> = _garageConfirm
    /** Garage commands still sending; only touched on the main thread. */
    private var garageSending = 0
    private var garageFollow: Job? = null

    val updateBannerState: StateFlow<UpdateBannerUiState> = updateController.state

    /** Notification categories this phone has turned off. */
    val notifyOff: StateFlow<Set<NotifyCategory>> =
        prefs.notifyOff.stateIn(viewModelScope, SharingStarted.Eagerly, emptySet())

    /** The scene running now, by id. */
    private val _sceneBusy = MutableStateFlow<String?>(null)
    val sceneBusy: StateFlow<String?> = _sceneBusy
    /** The plug a command is on its way to. */
    private val _plugBusy = MutableStateFlow<String?>(null)
    val plugBusy: StateFlow<String?> = _plugBusy

    /** What the last scene did, in a sentence, until shown. */
    private val _sceneResult = MutableStateFlow<String?>(null)
    val sceneResult: StateFlow<String?> = _sceneResult

    /** Goes up by one each time hearts should rain on this screen. */
    private val _heartsRain = MutableStateFlow(0)
    val heartsRain: StateFlow<Int> = _heartsRain
    private var heartsRainPlayed = 0

    /**
     * Whether shower [trigger] should play now. The counter outlives the
     * screen, so without this, coming back from Settings or a rotation would
     * replay the last shower.
     */
    fun claimHeartsRain(trigger: Int): Boolean {
        if (trigger <= heartsRainPlayed) return false
        heartsRainPlayed = trigger
        return true
    }

    /** The last 24 hours of rooms whose sheet was opened, by zone serial. */
    private val _history = MutableStateFlow<Map<String, ZoneHistory>>(emptyMap())
    val history: StateFlow<Map<String, ZoneHistory>> = _history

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

    private suspend fun refresh() {
        runCatching { house.snapshot() }
            .onSuccess {
                _snapshot.value = it
                _loadError.value = null
                _notEnrolled.value = false
                runCatching { HomeSync.handle(getApplication(), it, inApp = true) }
                    .onFailure { e -> Log.w(TAG, "Widget and notification update failed", e) }
                if (prefs.takeHeartsToShow(it.hearts, System.currentTimeMillis() / 1000.0)) {
                    _heartsRain.update { count -> count + 1 }
                }
            }
            .onFailure { e ->
                Log.w(TAG, "House refresh failed", e)
                _notEnrolled.value = e is DeviceNotAuthorizedException
                _loadError.value = e.message ?: e::class.java.simpleName
            }
    }

    fun setRoomMode(zone: HouseZone, mode: RoomMode) {
        // A set temperature still waiting to be sent goes along with the mode.
        val target = if (targetJobs.remove(zone.serial)?.also { it.cancel() } != null) {
            _pending.value[zone.serial]?.targetTempF
        } else {
            null
        }
        _pending.update { pending ->
            pending + (zone.serial to (pending[zone.serial] ?: PendingRoom()).copy(mode = mode))
        }
        sendRoom(zone, mode = mode, targetTempF = target)
    }

    /**
     * Moves the set temperature by [delta] degrees. Taps in quick succession
     * are sent as one change once they stop.
     */
    fun nudgeTarget(zone: HouseZone, delta: Int) {
        val snapshot = _snapshot.value ?: return
        val current = _pending.value[zone.serial]?.targetTempF ?: zone.settings.targetTempF
        val next = (current + delta).coerceIn(snapshot.minTargetTempF, snapshot.maxTargetTempF)
        if (next == current) return
        _pending.update { pending ->
            pending + (zone.serial to (pending[zone.serial] ?: PendingRoom()).copy(targetTempF = next))
        }
        targetJobs.remove(zone.serial)?.cancel()
        // A room changed in Kumo shows the unit's own state: a new set
        // temperature takes it over in that state, not in its saved one.
        val takeOverMode = if (zone.pausedByKumo) {
            _pending.value[zone.serial]?.mode ?: zone.effectiveMode
        } else {
            null
        }
        targetJobs[zone.serial] = viewModelScope.launch {
            delay(TARGET_DEBOUNCE_MS)
            targetJobs.remove(zone.serial)
            sendRoom(zone, mode = takeOverMode, targetTempF = next)
        }
    }

    /** The room's one-tap setting: this phone's choice, else Auto at the room's set temperature. */
    fun quickOnFor(zone: HouseZone): QuickOn =
        quickOn.value[zone.serial] ?: QuickOn(RoomMode.Auto.wire, zone.settings.targetTempF)

    /** One tap on a room's icon: off if it's on, else on to its one-tap setting. */
    fun toggleRoom(zone: HouseZone) {
        targetJobs.remove(zone.serial)?.cancel()
        val current = _pending.value[zone.serial]?.mode ?: zone.effectiveMode
        if (current != RoomMode.Off) {
            _pending.update { it + (zone.serial to PendingRoom(mode = RoomMode.Off)) }
            sendRoom(zone, mode = RoomMode.Off)
            return
        }
        val preset = quickOnFor(zone)
        _pending.update { it + (zone.serial to PendingRoom(preset.roomMode, preset.targetTempF)) }
        sendRoom(zone, mode = preset.roomMode, targetTempF = preset.targetTempF)
    }

    /**
     * Runs exactly the rooms in [serials]: off rooms in it turn on to their
     * one-tap setting, on rooms outside it turn off, the rest are left alone.
     */
    fun selectArea(serials: Collection<String>) {
        val zones = _snapshot.value?.zones ?: return
        zones.forEach { zone ->
            val on = (_pending.value[zone.serial]?.mode ?: zone.effectiveMode) != RoomMode.Off
            if (on != (zone.serial in serials)) toggleRoom(zone)
        }
    }

    fun setUnit(unit: TempUnit) {
        viewModelScope.launch { prefs.setUnit(unit) }
    }

    fun setRoomName(zone: HouseZone, name: String) {
        viewModelScope.launch { prefs.setRoomName(zone.serial, name) }
    }

    fun setQuickOn(zone: HouseZone, quickOn: QuickOn) {
        val snapshot = _snapshot.value
        val target = if (snapshot == null) {
            quickOn.targetTempF
        } else {
            quickOn.targetTempF.coerceIn(snapshot.minTargetTempF, snapshot.maxTargetTempF)
        }
        viewModelScope.launch { prefs.setQuickOn(zone.serial, quickOn.copy(targetTempF = target)) }
    }

    /** Warms the room up, or goes straight to its set temperature. */
    fun setWarmUp(zone: HouseZone, on: Boolean) {
        _pending.update { it + (zone.serial to (it[zone.serial] ?: PendingRoom())) }
        // A room set by hand is taken over as it is now, not as it was saved.
        sendRoom(zone, mode = zone.effectiveMode.takeIf { zone.pausedByKumo }, warmUp = on)
    }

    private fun sendRoom(
        zone: HouseZone,
        mode: RoomMode? = null,
        targetTempF: Int? = null,
        warmUp: Boolean? = null,
    ) {
        _commandError.value = null
        viewModelScope.launch {
            runCatching { house.setRoom(zone.serial, mode, targetTempF, warmUp) }
                .onFailure { e -> _commandError.value = "Couldn't change ${zone.name}: ${e.message}" }
            refresh()
            // Keep showing a set temperature still waiting to be sent.
            if (targetJobs[zone.serial] == null) {
                _pending.update { it - zone.serial }
            }
        }
    }

    fun resumeZone(zone: HouseZone) {
        _commandError.value = null
        viewModelScope.launch {
            runCatching { house.resumeZone(zone.serial) }
                .onFailure { e -> _commandError.value = "Couldn't resume ${zone.name}: ${e.message}" }
            refresh()
        }
    }

    fun setDoorLock(unlock: Boolean) {
        if (_lockSending.value != null) return
        _lockSending.value = !unlock
        _commandError.value = null
        viewModelScope.launch {
            runCatching { house.setDoorLock(unlock) }
                .onFailure { e ->
                    _commandError.value = "Couldn't ${if (unlock) "unlock" else "lock"} the door: ${e.message}"
                }
            // Keep "Locking…" up until the new state is in hand.
            refresh()
            _lockSending.value = null
        }
    }

    /** Opens, closes or stops the garage door from its tile; closing was confirmed there. */
    fun setGarage(action: String) = garage(GarageCommand(action, confirm = action == "close"))

    /**
     * Sends one garage command, then follows the door while it moves. Open
     * and stop always go out, even over a command still sending: they are
     * how a close that looks wrong gets stopped or reversed.
     */
    fun garage(command: GarageCommand) {
        val urgent = command.action == "open" || command.action == "stop"
        if (garageSending > 0 && !urgent) return
        garageSending++
        _garageBusy.value = true
        _commandError.value = null
        viewModelScope.launch {
            val sent = try {
                house.garage(command.action, command.position, command.on, command.confirm)
                true
            } catch (e: CancellationException) {
                throw e
            } catch (e: GarageConfirmNeededException) {
                _garageConfirm.value = command
                false
            } catch (e: Exception) {
                _commandError.value = "Couldn't reach the garage: ${e.message}"
                false
            } finally {
                garageSending--
                _garageBusy.value = garageSending > 0
            }
            refresh()
            if (sent) followGarage()
        }
    }

    /** Answers the confirmation the server asked for. */
    fun confirmGarage(approved: Boolean) {
        val command = _garageConfirm.value ?: return
        _garageConfirm.value = null
        if (approved) garage(command.copy(confirm = true))
    }

    /** The door takes about 15 seconds; show it moving. */
    private fun followGarage() {
        garageFollow?.cancel()
        garageFollow = viewModelScope.launch {
            repeat(GARAGE_FOLLOW_STEPS) {
                delay(GARAGE_FOLLOW_MS)
                refresh()
            }
        }
    }

    fun setPlug(id: String, on: Boolean) {
        if (_plugBusy.value != null) return
        _plugBusy.value = id
        _commandError.value = null
        viewModelScope.launch {
            runCatching { house.setPlug(id, on) }
                .onSuccess {
                    _snapshot.update { current ->
                        current?.copy(plugs = current.plugs.map { if (it.id == id) it.copy(on = on) else it })
                    }
                }
                .onFailure { e -> _commandError.value = "Couldn't turn it ${if (on) "on" else "off"}: ${e.message}" }
            _plugBusy.value = null
        }
    }

    // --- Routines (rooms set at times of day, kept on the server) ---

    private val _routineBusy = MutableStateFlow(false)
    val routineBusy: StateFlow<Boolean> = _routineBusy
    private val _routineError = MutableStateFlow<String?>(null)
    val routineError: StateFlow<String?> = _routineError

    fun clearRoutineError() {
        _routineError.value = null
    }

    /** Adds [routine], or replaces the one with its id. */
    fun saveRoutine(routine: HouseRoutine, onDone: () -> Unit = {}) {
        changeRoutines(onDone) { current ->
            if (routine.id.isNotEmpty() && current.any { it.id == routine.id }) {
                current.map { if (it.id == routine.id) routine else it }
            } else {
                current + routine
            }
        }
    }

    fun deleteRoutine(id: String, onDone: () -> Unit = {}) {
        changeRoutines(onDone) { current -> current.filterNot { it.id == id } }
    }

    /** Pauses every routine (until the start of [until], `YYYY-MM-DD`, if given) or resumes them. */
    fun pauseRoutines(paused: Boolean, until: String? = null) {
        if (_routineBusy.value) return
        _routineBusy.value = true
        _routineError.value = null
        viewModelScope.launch {
            runCatching {
                house.pauseRoutines(paused, until)
                _snapshot.value = house.snapshot()
            }.onFailure { e -> _routineError.value = "Couldn't ${if (paused) "pause" else "resume"} routines: ${e.message}" }
            _routineBusy.value = false
        }
    }

    /**
     * Applies [change] to the server's latest routines, read just before
     * saving, so another phone's recent edits are kept.
     */
    private fun changeRoutines(onDone: () -> Unit, change: (List<HouseRoutine>) -> List<HouseRoutine>) {
        if (_routineBusy.value) return
        _routineBusy.value = true
        _routineError.value = null
        viewModelScope.launch {
            runCatching {
                val latest = house.snapshot()
                _snapshot.value = latest
                house.saveRoutines(change(latest.routines))
            }
                .onSuccess { saved ->
                    _snapshot.update { it?.copy(routines = saved) }
                    onDone()
                }
                .onFailure { e -> _routineError.value = "Couldn't save the routine: ${e.message}" }
            _routineBusy.value = false
        }
    }

    // --- Nightlight (a Bluetooth Hatch Rest this phone drives directly) ---

    /** Set by the screen once Bluetooth permission is granted; Goodnight skips the light without it. */
    var nightlightAllowed = false

    private val hatch = HatchRest(application, viewModelScope)
    private val _nightlight = MutableStateFlow(NightlightUi())
    val nightlight: StateFlow<NightlightUi> = _nightlight
    val nightlightGoodnight: StateFlow<NightlightState> =
        prefs.nightlightGoodnight.stateIn(viewModelScope, SharingStarted.Eagerly, NightlightState.GOODNIGHT)
    private var nightlightJob: Job? = null

    /** Reads the light, e.g. when its sheet opens. */
    fun refreshNightlight() {
        nightlightJob?.cancel()
        nightlightJob = viewModelScope.launch { runNightlight { hatch.read(prefs.nightlightAddress.first()) } }
    }

    /** Shows [state] at once and sends it after a short pause, so a dragged slider sends once. */
    fun setNightlight(state: NightlightState) {
        _nightlight.update { it.copy(state = state) }
        nightlightJob?.cancel()
        nightlightJob = viewModelScope.launch {
            delay(NIGHTLIGHT_DEBOUNCE_MS)
            runNightlight { hatch.apply(prefs.nightlightAddress.first(), state) }
        }
    }

    /** The device the user picked from the nearby list. */
    fun chooseNightlight(address: String) {
        nightlightJob?.cancel()
        nightlightJob = viewModelScope.launch {
            prefs.setNightlightAddress(address)
            _nightlight.update { it.copy(choices = emptyList()) }
            runNightlight { hatch.read(address) }
        }
    }

    fun saveNightlightForGoodnight(state: NightlightState) {
        viewModelScope.launch { prefs.setNightlightGoodnight(state) }
    }

    private suspend fun runNightlight(action: suspend () -> Pair<String, NightlightState>) {
        _nightlight.update { it.copy(busy = true, error = null) }
        try {
            val (address, state) = action()
            prefs.setNightlightAddress(address)
            _nightlight.update { NightlightUi(state = state, reached = true) }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.w(TAG, "Nightlight failed", e)
            // A remembered device that's gone or wrong is forgotten, so the
            // next try looks again.
            if (e is NightlightNotFoundException || e is NotANightlightException) prefs.clearNightlightAddress()
            _nightlight.update {
                it.copy(
                    busy = false,
                    error = e.message ?: "The nightlight didn't answer",
                    choices = (e as? NightlightNotFoundException)?.nearby.orEmpty(),
                )
            }
        }
    }

    override fun onCleared() {
        hatch.close()
    }

    fun runScene(scene: HouseScene) {
        if (_sceneBusy.value != null) return
        _sceneBusy.value = scene.id
        _commandError.value = null
        if (scene.nightlight && nightlightAllowed) {
            nightlightJob?.cancel()
            nightlightJob = viewModelScope.launch {
                val goodnight = prefs.nightlightGoodnight.first()
                runNightlight { hatch.apply(prefs.nightlightAddress.first(), goodnight) }
            }
        }
        viewModelScope.launch {
            runCatching { house.runScene(scene.id) }
                .onSuccess { outcome ->
                    val done = buildList {
                        if (outcome.doorLocked) add("door locked")
                        if (outcome.roomsSet.isNotEmpty()) {
                            add(if (outcome.roomsSet.size == 1) "1 room set" else "${outcome.roomsSet.size} rooms set")
                        }
                    }
                    _sceneResult.value = when {
                        outcome.errors.isEmpty() -> "${scene.name}: ${done.joinToString(", ").ifEmpty { "done" }}"
                        else -> "${scene.name}: ${outcome.errors.joinToString("; ")}"
                    }
                }
                .onFailure { e -> _commandError.value = "Couldn't run ${scene.name}: ${e.message}" }
            _sceneBusy.value = null
            refresh()
        }
    }

    fun clearSceneResult() {
        _sceneResult.value = null
    }

    /** Hearts for everyone else's phone, and a shower here to show they went. */
    fun sendHearts() {
        _heartsRain.update { it + 1 }
        viewModelScope.launch {
            runCatching { house.sendHearts() }
                .onSuccess { prefs.recordHeartsSent(it) }
                .onFailure { e -> Log.w(TAG, "Hearts didn't send", e) }
        }
    }

    fun loadHistory(serial: String) {
        viewModelScope.launch {
            runCatching { house.history(serial) }
                .onSuccess { history -> _history.update { it + (serial to history) } }
                .onFailure { e -> Log.w(TAG, "History for $serial failed", e) }
        }
    }

    fun setNotify(category: NotifyCategory, on: Boolean) {
        viewModelScope.launch { prefs.setNotify(category, on) }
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
        const val GARAGE_FOLLOW_MS = 2_000L
        const val GARAGE_FOLLOW_STEPS = 12
        const val TARGET_DEBOUNCE_MS = 700L
        const val NIGHTLIGHT_DEBOUNCE_MS = 400L
    }
}

/** The nightlight as the screen shows it. */
data class NightlightUi(
    val state: NightlightState? = null,
    /** Reached the light at least once since the screen opened. */
    val reached: Boolean = false,
    val busy: Boolean = false,
    val error: String? = null,
    /** Devices seen when none looked like the nightlight, for the user to pick. */
    val choices: List<NearbyDevice> = emptyList(),
)
