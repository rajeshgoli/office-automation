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
            "settings": {"sensor_mac": "AA", "mode": "heat", "target_temp_f": 70},
            "sensor": {"mac": "AA", "name": "Lite 1", "stale": false, "zone_serial": "Z1",
                       "reading": {"temp_c": 19.4, "humidity": 41.0, "co2_ppm": 612, "pm25": 3,
                                   "pm10": 4, "battery": 100, "received_at": 1765319000.25}},
            "manual_hold_until": 1765320800.5,
            "automation_status": "Heating: 67.0F below 68.5F",
            "activity": "heating"
          }],
          "sensors": [{"mac": "AA", "name": "Lite 1", "stale": true, "zone_serial": null, "reading": null}],
          "zones_updated_at": 1765319010.75,
          "kumo_error": null,
          "sensor_stale_seconds": 1200,
          "recent_actions": [{"timestamp": "2026-12-09 14:25:54", "zone_serial": "front-door-lock",
                              "zone_name": "Front door", "action": "unlock", "setpoint_c": null,
                              "temp_c": null, "source": "manual", "reason": null}],
          "default_zone_settings": {"sensor_mac": null, "mode": "off", "target_temp_f": 68},
          "band_half_width_f": 1.5, "min_target_temp_f": 55, "max_target_temp_f": 85,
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
        assertEquals(RoomMode.Heat, zone.settings.roomMode)
        assertEquals(70, zone.settings.targetTempF)
        assertEquals("heating", zone.activity)
        assertEquals(612, zone.reading!!.co2Ppm)
        // The fresh monitor reading wins over the unit's own coarse one.
        assertEquals(19.4, zone.temperatureC!!, 0.0)
        assertEquals(1765320800.5, zone.manualHoldUntil!!, 0.0)
        assertEquals(1.5, snapshot.bandHalfWidthF, 0.0)
        assertEquals(85, snapshot.maxTargetTempF)

        val lock = snapshot.lock!!
        assertEquals(true, lock.locked)
        assertEquals(30, lock.batteryPercent)
        assertTrue(lock.allowUnlock)
    }

    @Test
    fun staleMonitorFallsBackToTheUnit() {
        val zone = json.decodeFromString(
            HouseZone.serializer(),
            """{"serial": "Z1", "name": "Den", "room_temp_c": 21.0,
                "sensor": {"mac": "AA", "name": "Lite", "stale": true,
                           "reading": {"temp_c": 19.0, "received_at": 1.0}}}""",
        )
        assertNull(zone.reading)
        assertEquals(21.0, zone.temperatureC!!, 0.0)
        assertEquals(RoomMode.Off, zone.settings.roomMode)
    }

    @Test
    fun aRoomChangedInKumoShowsTheUnitsOwnState() {
        val running = json.decodeFromString(
            HouseZone.serializer(),
            """{"serial": "Z1", "name": "Den", "mode": "heat", "paused_by_kumo": true,
                "settings": {"mode": "off", "target_temp_f": 68}}""",
        )
        assertEquals(RoomMode.Auto, running.effectiveMode)
        val stopped = running.copy(mode = "off", settings = HouseZoneSettings(mode = "auto"))
        assertEquals(RoomMode.Off, stopped.effectiveMode)
        // Not paused: the room's setting here.
        assertEquals(RoomMode.Auto, stopped.copy(pausedByKumo = false).effectiveMode)
    }

    @Test
    fun routinesAndDustHistoryParse() {
        val snapshot = json.decodeFromString(
            HouseSnapshot.serializer(),
            """{"routines": [{"id": "r1", "at": "06:00", "enabled": true,
                "rooms": [{"serial": "Z1", "mode": "auto", "target_temp_f": 70},
                          {"serial": "Z2", "mode": "off", "target_temp_f": null}]}]}""",
        )
        val routine = snapshot.routines.single()
        assertEquals(360, routine.minuteOfDay)
        assertTrue(routine.rooms[0].on)
        assertEquals(70, routine.rooms[0].targetTempF)
        assertEquals(false, routine.rooms[1].on)
        assertNull(HouseRoutine(at = "25:00").minuteOfDay)

        val history = json.decodeFromString(
            ZoneHistory.serializer(),
            """{"serial": "Z1", "points": [{"at": 1.0, "pm25": 4.5, "pm10": 6.0}]}""",
        )
        assertEquals(4.5, history.points.single().pm25!!, 0.0)
    }

    @Test
    fun unknownModeReadsAsOff() {
        assertEquals(RoomMode.Off, RoomMode.fromWire("dry"))
        assertEquals(RoomMode.Auto, RoomMode.fromWire("auto"))
        assertEquals(RoomMode.Cool, RoomMode.fromWire("cool"))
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

    @Test
    fun parsesScenesAlertsPollenAndHearts() {
        val house = json.decodeFromString(
            HouseSnapshot.serializer(),
            """
            {
              "enabled": true, "zones": [],
              "scenes": [{"id": "goodnight", "name": "Goodnight"}],
              "groups": [{"id": "bedrooms", "name": "Bedrooms", "serials": ["A", "B"]}],
              "alerts": [{"id": "door:1700000000", "kind": "door_unlocked", "zone_serial": null,
                          "title": "Front door is unlocked", "body": "Unlocked since 10:02 PM.",
                          "since": 1700000000.5}],
              "pollen": {"date": "2026-04-03", "updated_at": 1.0,
                         "types": [{"code": "TREE", "name": "Tree", "index": 4, "category": "High", "in_season": true},
                                   {"code": "WEED", "name": "Weed", "index": null, "category": null, "in_season": false}],
                         "plants": []},
              "hearts": {"id": 1700000000123, "sent_at": 1700000000.123}
            }
            """.trimIndent(),
        )
        assertEquals("Goodnight", house.scenes.single().name)
        assertEquals(listOf("A", "B"), house.groups.single().serials)
        assertEquals(NotifyCategory.Door, NotifyCategory.forKind(house.alerts.single().kind))
        assertEquals(4, house.pollen?.types?.first()?.index)
        assertNull(house.pollen?.types?.last()?.index)
        assertEquals(1700000000123L, house.hearts?.id)
    }

    @Test
    fun parsesZoneHistory() {
        val history = json.decodeFromString(
            ZoneHistory.serializer(),
            """
            {"serial": "Z", "hours": 24, "target_temp_f": 69, "mode": "heat",
             "points": [{"at": 1.0, "temp_c": 20.5, "humidity": 41.0, "co2_ppm": 812.5}],
             "actions": [{"at": 2.0, "action": "heat"}]}
            """.trimIndent(),
        )
        assertEquals(20.5, history.points.single().tempC!!, 0.0)
        assertEquals("heat", history.actions.single().action)
    }
}
