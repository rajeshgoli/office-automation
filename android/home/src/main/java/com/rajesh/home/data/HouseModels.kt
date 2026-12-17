package com.rajesh.home.data

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/** `GET /house`: rooms and the front door. */
@Serializable
data class HouseSnapshot(
    val enabled: Boolean = false,
    @SerialName("active_control_enabled") val activeControlEnabled: Boolean = false,
    /** In the household's order: the room used most comes first. */
    val zones: List<HouseZone> = emptyList(),
    @SerialName("kumo_error") val kumoError: String? = null,
    /** A room set to heat starts this far below its set temperature and stops this far above. */
    @SerialName("band_half_width_f") val bandHalfWidthF: Double = 1.5,
    /** A warm-up starts this far above a room's set temperature; 0 from a server without warm-ups. */
    @SerialName("warm_up_boost_f") val warmUpBoostF: Int = 0,
    /** A warm-up never aims above this. */
    @SerialName("warm_up_max_f") val warmUpMaxF: Int = 82,
    @SerialName("min_target_temp_f") val minTargetTempF: Int = 55,
    @SerialName("max_target_temp_f") val maxTargetTempF: Int = 85,
    /** Absent when no front door lock is configured. */
    val lock: HouseLock? = null,
    /** Absent when no garage door is configured. */
    val garage: HouseGarage? = null,
    /** One-tap scenes such as Goodnight. */
    val scenes: List<HouseScene> = emptyList(),
    /** Rooms turned on or off together, such as Bedrooms. */
    val groups: List<HouseGroup> = emptyList(),
    /** "heat" or "cool": one outdoor unit serves every room, so they all go one way. */
    val direction: String? = null,
    /** The group (or "off") suggested for this time of day; absent when none is. */
    @SerialName("suggested_group") val suggestedGroup: String? = null,
    /** Conditions worth a notification; a phone notifies once per id. */
    val alerts: List<HouseAlert> = emptyList(),
    /** Today's outdoor pollen; absent without a pollen API key. */
    val pollen: HousePollen? = null,
    /** The last hearts someone sent. */
    val hearts: HouseHearts? = null,
    /** Smart plugs, such as a lamp; empty when none are configured. */
    val plugs: List<HousePlug> = emptyList(),
    /** Rooms set at times of day, every day, in time order. Shared by every phone. */
    val routines: List<HouseRoutine> = emptyList(),
    /** Every routine is paused, e.g. for a vacation. */
    @SerialName("routines_paused") val routinesPaused: Boolean = false,
    /** Local `YYYY-MM-DD`: routines start again at the start of that day. */
    @SerialName("routines_paused_until") val routinesPausedUntil: String? = null,
)

/** At [at] (local `HH:MM`, every day) the rooms are set as listed. */
@Serializable
data class HouseRoutine(
    /** Empty for a new routine; the server assigns one. */
    val id: String = "",
    val at: String,
    val enabled: Boolean = true,
    val rooms: List<HouseRoutineRoom> = emptyList(),
) {
    /** Minutes past midnight, or null if [at] isn't `HH:MM`. */
    val minuteOfDay: Int?
        get() {
            val parts = at.split(":")
            val hour = parts.getOrNull(0)?.toIntOrNull() ?: return null
            val minute = parts.getOrNull(1)?.toIntOrNull() ?: return null
            return if (hour in 0..23 && minute in 0..59) hour * 60 + minute else null
        }
}

@Serializable
data class HouseRoutineRoom(
    val serial: String,
    /** off, or auto for on. */
    val mode: String,
    /** Absent keeps the room's set temperature. */
    @SerialName("target_temp_f") val targetTempF: Int? = null,
    /** Run the room warmer first, then ease down to its set temperature. */
    @SerialName("warm_up") val warmUp: Boolean = false,
) {
    val on: Boolean get() = mode != "off"
}

@Serializable
data class HousePlug(
    val id: String,
    val name: String,
    /** Null until the cloud has reported it. */
    val on: Boolean? = null,
    val available: Boolean = true,
)

@Serializable
data class HouseScene(
    val id: String,
    val name: String,
    /** This phone turns its nightlight on too. */
    val nightlight: Boolean = false,
)

@Serializable
data class HouseGroup(
    val id: String,
    val name: String,
    /** Its rooms, in the household's order. */
    val serials: List<String> = emptyList(),
)

@Serializable
data class HouseAlert(
    val id: String,
    /** door_unlocked, very_stale, dusty, battery_low, monitor_offline or pollen_high. */
    val kind: String,
    @SerialName("zone_serial") val zoneSerial: String? = null,
    val title: String,
    val body: String,
    val since: Double = 0.0,
)

@Serializable
data class PollenLevel(
    val code: String,
    val name: String,
    /** Universal Pollen Index, 0 (none) to 5 (very high); absent out of season. */
    val index: Int? = null,
    val category: String? = null,
    @SerialName("in_season") val inSeason: Boolean = false,
)

@Serializable
data class HousePollen(
    val date: String,
    val types: List<PollenLevel> = emptyList(),
    /** In season, worst first. */
    val plants: List<PollenLevel> = emptyList(),
    @SerialName("updated_at") val updatedAt: Double = 0.0,
)

@Serializable
data class HouseHearts(
    /** Unix milliseconds it was sent. */
    val id: Long,
    @SerialName("sent_at") val sentAt: Double,
)

@Serializable
data class SceneOutcome(
    @SerialName("rooms_set") val roomsSet: List<String> = emptyList(),
    @SerialName("door_locked") val doorLocked: Boolean = false,
    val errors: List<String> = emptyList(),
)

/** `GET /house/zones/{serial}/history`. */
@Serializable
data class ZoneHistory(
    val serial: String,
    val hours: Int = 24,
    /** Ten-minute averages, oldest first; empty without an air monitor. */
    val points: List<HistoryPoint> = emptyList(),
    val actions: List<HistoryAction> = emptyList(),
    @SerialName("target_temp_f") val targetTempF: Int = 68,
    val mode: String = "off",
)

@Serializable
data class HistoryPoint(
    val at: Double,
    @SerialName("temp_c") val tempC: Double? = null,
    val humidity: Double? = null,
    @SerialName("co2_ppm") val co2Ppm: Double? = null,
    val pm25: Double? = null,
    val pm10: Double? = null,
)

@Serializable
data class HistoryAction(val at: Double, val action: String)

@Serializable
data class HouseSensorReading(
    @SerialName("temp_c") val tempC: Double? = null,
    val humidity: Double? = null,
    @SerialName("co2_ppm") val co2Ppm: Int? = null,
    val pm25: Int? = null,
    val pm10: Int? = null,
    val battery: Int? = null,
    @SerialName("received_at") val receivedAt: Double = 0.0,
)

@Serializable
data class HouseSensor(
    val mac: String,
    val name: String,
    val reading: HouseSensorReading? = null,
    val stale: Boolean = true,
)

/** What a room is set to. */
enum class RoomMode(val wire: String, val label: String) {
    Off("off", "Off"),
    /** On: heats or cools with the rest of the house. */
    Auto("auto", "On"),
    Heat("heat", "Heat"),
    Cool("cool", "Cool");

    companion object {
        fun fromWire(value: String): RoomMode = entries.firstOrNull { it.wire == value } ?: Off
    }
}

@Serializable
data class HouseZoneSettings(
    @SerialName("sensor_mac") val sensorMac: String? = null,
    val mode: String = "off",
    @SerialName("target_temp_f") val targetTempF: Int = 68,
) {
    val roomMode: RoomMode get() = RoomMode.fromWire(mode)
}

/** A room running warm first, so that walls and floor are warm and not only the air. */
@Serializable
data class WarmUp(
    /** What the room is heated to right now. */
    @SerialName("target_temp_f") val targetTempF: Int,
    /** When it starts easing down to the set temperature. */
    @SerialName("holds_until") val holdsUntil: Double,
    /** When it is back at the set temperature. */
    @SerialName("ends_at") val endsAt: Double,
)

@Serializable
data class HouseZone(
    val serial: String,
    val name: String,
    val connected: Boolean = false,
    /** What the indoor unit is doing right now: off, heat, cool, auto, dry or vent. */
    val mode: String = "off",
    @SerialName("room_temp_c") val roomTempC: Double? = null,
    val settings: HouseZoneSettings = HouseZoneSettings(),
    val sensor: HouseSensor? = null,
    @SerialName("manual_hold_until") val manualHoldUntil: Double? = null,
    /** Changed in the Kumo app or on the remote: OA leaves it alone until it's changed here. */
    @SerialName("paused_by_kumo") val pausedByKumo: Boolean = false,
    /** The room is being heated above its set temperature for a while. */
    @SerialName("warm_up") val warmUp: WarmUp? = null,
    /** heating, cooling, idle or off. */
    val activity: String = "off",
) {
    /**
     * Whether the room is on, as the household sees it: the unit's own state
     * while a Kumo-side change has paused OA, else the room's setting here.
     */
    val effectiveMode: RoomMode
        get() = when {
            !pausedByKumo -> settings.roomMode
            mode == "off" -> RoomMode.Off
            else -> RoomMode.Auto
        }

    /** Fresh air-monitor reading, if the room has one. */
    val reading: HouseSensorReading?
        get() = sensor?.takeIf { !it.stale }?.reading

    /** The room's temperature: its air monitor when fresh, else the unit's own coarse reading. */
    val temperatureC: Double?
        get() = reading?.tempC ?: roomTempC
}

@Serializable
data class HouseGarage(
    val name: String = "Garage",
    /** The ratgdo board is connected. */
    val online: Boolean = false,
    /** open, closed, opening, closing or stopped; null until the board reports. */
    val state: String? = null,
    @SerialName("state_changed_at") val stateChangedAt: Double? = null,
    /** 0 (closed) to 100 (open). */
    val position: Int? = null,
    /** Something is breaking the opener's safety beam. */
    val obstruction: Boolean? = null,
    val light: Boolean? = null,
    /** The opener's motion sensor sees someone. */
    val motion: Boolean? = null,
    /** The opener ignores its wireless remotes and keypad. */
    @SerialName("remotes_locked") val remotesLocked: Boolean? = null,
    /** Times the door has opened, as the opener counts it. */
    val openings: Long? = null,
    @SerialName("opening_seconds") val openingSeconds: Double? = null,
    @SerialName("closing_seconds") val closingSeconds: Double? = null,
    @SerialName("updated_at") val updatedAt: Double? = null,
)

@Serializable
data class HouseLock(
    val name: String? = null,
    val locked: Boolean? = null,
    @SerialName("state_changed_at") val stateChangedAt: Double? = null,
    @SerialName("battery_percent") val batteryPercent: Int? = null,
    val online: Boolean? = null,
    @SerialName("updated_at") val updatedAt: Double? = null,
    val error: String? = null,
    /** The lock itself reported [locked], rather than it being what was last sent to it. */
    val confirmed: Boolean = true,
    @SerialName("allow_unlock") val allowUnlock: Boolean = false,
)
