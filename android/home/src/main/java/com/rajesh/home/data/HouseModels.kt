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
    @SerialName("min_target_temp_f") val minTargetTempF: Int = 55,
    @SerialName("max_target_temp_f") val maxTargetTempF: Int = 85,
    /** Absent when no front door lock is configured. */
    val lock: HouseLock? = null,
)

@Serializable
data class HouseSensorReading(
    @SerialName("temp_c") val tempC: Double? = null,
    val humidity: Double? = null,
    @SerialName("co2_ppm") val co2Ppm: Int? = null,
    val pm25: Int? = null,
    val pm10: Int? = null,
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
    /** Heats or cools, whichever the room needs. */
    Auto("auto", "Auto"),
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
    /** heating, cooling, idle or off. */
    val activity: String = "off",
) {
    /** Fresh air-monitor reading, if the room has one. */
    val reading: HouseSensorReading?
        get() = sensor?.takeIf { !it.stale }?.reading

    /** The room's temperature: its air monitor when fresh, else the unit's own coarse reading. */
    val temperatureC: Double?
        get() = reading?.tempC ?: roomTempC
}

@Serializable
data class HouseLock(
    val name: String? = null,
    val locked: Boolean? = null,
    @SerialName("state_changed_at") val stateChangedAt: Double? = null,
    @SerialName("battery_percent") val batteryPercent: Int? = null,
    val online: Boolean? = null,
    @SerialName("updated_at") val updatedAt: Double? = null,
    val error: String? = null,
    @SerialName("allow_unlock") val allowUnlock: Boolean = false,
)
