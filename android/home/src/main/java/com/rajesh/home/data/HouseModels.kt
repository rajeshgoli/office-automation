package com.rajesh.home.data

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/** `GET /house`: zones, air monitors, the front door lock and recent changes. */
@Serializable
data class HouseSnapshot(
    val enabled: Boolean = false,
    @SerialName("active_control_enabled") val activeControlEnabled: Boolean = false,
    val zones: List<HouseZone> = emptyList(),
    val sensors: List<HouseSensor> = emptyList(),
    @SerialName("zones_updated_at") val zonesUpdatedAt: Double? = null,
    @SerialName("kumo_error") val kumoError: String? = null,
    @SerialName("recent_actions") val recentActions: List<HouseAction> = emptyList(),
    /** Absent when no front door lock is configured. */
    val lock: HouseLock? = null,
)

@Serializable
data class HouseSensorReading(
    @SerialName("temp_c") val tempC: Double? = null,
    val humidity: Double? = null,
    @SerialName("co2_ppm") val co2Ppm: Int? = null,
    val pm25: Int? = null,
    val battery: Int? = null,
    @SerialName("received_at") val receivedAt: Double = 0.0,
)

@Serializable
data class HouseSensor(
    val mac: String,
    val name: String,
    val reading: HouseSensorReading? = null,
    val stale: Boolean = true,
    @SerialName("zone_serial") val zoneSerial: String? = null,
)

@Serializable
data class HouseZoneSettings(
    @SerialName("sensor_mac") val sensorMac: String? = null,
    @SerialName("automation_enabled") val automationEnabled: Boolean = false,
    @SerialName("heat_on_temp_f") val heatOnTempF: Int = 0,
    @SerialName("heat_off_temp_f") val heatOffTempF: Int = 0,
    @SerialName("cool_enabled") val coolEnabled: Boolean = false,
    @SerialName("cool_off_temp_f") val coolOffTempF: Int = 0,
    @SerialName("cool_on_temp_f") val coolOnTempF: Int = 0,
)

@Serializable
data class HouseZone(
    val serial: String,
    val name: String,
    val connected: Boolean = false,
    val power: Boolean = false,
    val mode: String = "off",
    @SerialName("room_temp_c") val roomTempC: Double? = null,
    @SerialName("heat_setpoint_c") val heatSetpointC: Double? = null,
    @SerialName("cool_setpoint_c") val coolSetpointC: Double? = null,
    val settings: HouseZoneSettings = HouseZoneSettings(),
    val sensor: HouseSensor? = null,
    @SerialName("manual_hold_until") val manualHoldUntil: Double? = null,
    @SerialName("automation_status") val automationStatus: String? = null,
) {
    val activeSetpointC: Double?
        get() = when (mode) {
            "heat" -> heatSetpointC
            "cool" -> coolSetpointC
            else -> null
        }
}

@Serializable
data class HouseAction(
    val timestamp: String,
    @SerialName("zone_serial") val zoneSerial: String = "",
    @SerialName("zone_name") val zoneName: String? = null,
    val action: String,
    @SerialName("setpoint_c") val setpointC: Double? = null,
    val source: String = "",
    val reason: String? = null,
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
    @SerialName("allow_unlock") val allowUnlock: Boolean = false,
)
