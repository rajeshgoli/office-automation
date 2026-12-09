package com.rajesh.home.data

import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class HouseModelsTest {
    private val json = Json { ignoreUnknownKeys = true; coerceInputValues = true }

    /** Shaped like the server's `GET /house`: flattened zone and lock fields, float timestamps. */
    private val snapshotJson = """
        {
          "enabled": true,
          "active_control_enabled": true,
          "zones": [{
            "serial": "Z1", "name": "Living room", "connected": true, "power": true,
            "mode": "heat", "room_temp_c": 20.0, "heat_setpoint_c": 21.5, "cool_setpoint_c": null,
            "settings": {"sensor_mac": "AA", "automation_enabled": true, "heat_on_temp_f": 66,
                         "heat_off_temp_f": 69, "cool_enabled": false, "cool_off_temp_f": 74, "cool_on_temp_f": 77},
            "sensor": {"mac": "AA", "name": "Lite 1", "stale": false, "zone_serial": "Z1",
                       "reading": {"temp_c": 19.4, "humidity": 41.0, "co2_ppm": 612, "pm25": 3,
                                   "pm10": 4, "battery": 100, "received_at": 1765319000.25}},
            "manual_hold_until": 1765320800.5,
            "automation_status": "Holding: 67.0F inside 66-69F"
          }],
          "sensors": [{"mac": "AA", "name": "Lite 1", "stale": true, "zone_serial": null, "reading": null}],
          "zones_updated_at": 1765319010.75,
          "kumo_error": null,
          "sensor_stale_seconds": 1200,
          "recent_actions": [{"timestamp": "2026-12-09 14:25:54", "zone_serial": "front-door-lock",
                              "zone_name": "Front door", "action": "unlock", "setpoint_c": null,
                              "temp_c": null, "source": "manual", "reason": null}],
          "default_zone_settings": {"sensor_mac": null, "automation_enabled": false, "heat_on_temp_f": 66,
                                    "heat_off_temp_f": 69, "cool_enabled": false, "cool_off_temp_f": 74, "cool_on_temp_f": 77},
          "lock": {"name": "Front door", "model": "DDL", "locked": true, "state_changed_at": 1765319169,
                   "battery_percent": 30, "online": true, "rssi_dbm": -60, "auto_lock": false,
                   "updated_at": 1765319170.1, "error": null, "allow_unlock": true}
        }
    """.trimIndent()

    @Test
    fun decodesServerSnapshot() {
        val snapshot = json.decodeFromString(HouseSnapshot.serializer(), snapshotJson)

        val zone = snapshot.zones.single()
        assertEquals("heat", zone.mode)
        assertEquals(21.5, zone.activeSetpointC!!, 0.0)
        assertEquals(66, zone.settings.heatOnTempF)
        assertEquals(612, zone.sensor!!.reading!!.co2Ppm)
        assertEquals(1765320800.5, zone.manualHoldUntil!!, 0.0)
        assertNull(snapshot.sensors.single().reading)

        val lock = snapshot.lock!!
        assertEquals(true, lock.locked)
        assertEquals(30, lock.batteryPercent)
        assertTrue(lock.allowUnlock)
        assertEquals("unlock", snapshot.recentActions.single().action)
    }

    @Test
    fun lockIsOptional() {
        val snapshot = json.decodeFromString(HouseSnapshot.serializer(), """{"zones": [], "sensors": []}""")
        assertNull(snapshot.lock)
        assertFalse(snapshot.activeControlEnabled)
    }

    @Test
    fun lockWithUnknownStateDecodes() {
        val lock = json.decodeFromString(
            HouseLock.serializer(),
            """{"updated_at": null, "error": "login failed", "allow_unlock": false}""",
        )
        assertNull(lock.locked)
        assertEquals("login failed", lock.error)
    }
}
