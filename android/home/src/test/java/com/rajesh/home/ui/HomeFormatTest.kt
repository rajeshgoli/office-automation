package com.rajesh.home.ui

import com.rajesh.home.data.HouseLock
import com.rajesh.home.data.HouseSnapshot
import com.rajesh.home.data.HouseZone
import com.rajesh.home.data.RoomMode
import com.rajesh.home.data.TempUnit
import com.rajesh.home.data.WarmUp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class HomeFormatTest {
    @Test
    fun freshnessFollowsCo2() {
        assertEquals("Fresh", freshness(450)?.label)
        assertEquals("Okay", freshness(950)?.label)
        assertEquals("Stale", freshness(1500)?.label)
        assertEquals("Very stale", freshness(2400)?.label)
        assertNull(freshness(null))
    }

    @Test
    fun theWorseParticleSizeCounts() {
        assertEquals("Clean", particles(3, 4)?.label)
        assertEquals("Some dust", particles(12, 20)?.label)
        // Coarse dust can be high while fine particles are low.
        assertEquals("Dusty", particles(5, 200)?.label)
        assertEquals("Very dusty", particles(80, 30)?.label)
        assertEquals("Clean", particles(null, 10)?.label)
        assertNull(particles(null, null))
    }

    @Test
    fun humidityInWords() {
        assertEquals("Dry", humidityNote(25.0))
        assertEquals("Comfortable", humidityNote(41.0))
        assertEquals("Humid", humidityNote(65.0))
    }

    @Test
    fun setTemperaturesInCelsiusShowToTheNearestHalfDegree() {
        assertEquals("70°", setTemp(70, TempUnit.F))
        assertEquals("20°", setTemp(68, TempUnit.C))
        assertEquals("20.5°", setTemp(69, TempUnit.C))
        assertEquals("21°", setTemp(70, TempUnit.C))
    }

    @Test
    fun roomTemperaturesFollowTheUnit() {
        assertEquals("68°", roomTemp(20.0, TempUnit.F))
        assertEquals("68.0°", roomTemp(20.0, TempUnit.F, precise = true))
        assertEquals("20°", roomTemp(20.2, TempUnit.C))
        assertEquals("20.2°", roomTemp(20.2, TempUnit.C, precise = true))
        assertEquals("–", roomTemp(null, TempUnit.C))
    }

    @Test
    fun thisPhonesRoomNamesReplaceTheHeatPumps() {
        val snapshot = HouseSnapshot(
            zones = listOf(HouseZone(serial = "A", name = "guest room"), HouseZone(serial = "B", name = "Den")),
        )
        val named = snapshot.withRoomNames(mapOf("A" to "Guest suite"))
        assertEquals(listOf("Guest suite", "Den"), named.zones.map { it.name })
    }

    @Test
    fun theFrontDoorAlwaysSaysSomethingUseful() {
        val lock = HouseLock(locked = false, confirmed = false)
        assertEquals("Unlocked", lockStatus(lock, sending = null))
        assertEquals("Locking…", lockStatus(lock, sending = true))
        assertEquals("Locked · waiting for the lock to confirm", lockStatus(lock.copy(locked = true), sending = null))
        assertEquals("Locked", lockStatus(HouseLock(locked = true), sending = null))
        assertEquals("Can't tell if it's locked", lockStatus(HouseLock(), sending = null))
    }

    @Test
    fun aRoomWarmingUpSaysHowWarm() {
        val zone = HouseZone(
            serial = "Z1",
            name = "Den",
            connected = true,
            activity = "heating",
            warmUp = WarmUp(targetTempF = 77, holdsUntil = 1.0, endsAt = 2.0),
        )
        assertEquals("Warming up to 77°", roomStatus(zone, RoomMode.Auto, 69, TempUnit.F))
        assertEquals("Heating to 69°", roomStatus(zone.copy(warmUp = null), RoomMode.Auto, 69, TempUnit.F))
    }

    @Test
    fun aWarmUpIsOfferedOnlyWhenItWouldWarm() {
        val house = HouseSnapshot(warmUpBoostF = 8, warmUpMaxF = 82, direction = "heat")
        assertEquals(77, warmUpFirstTarget(house, 69))
        assertEquals(82, warmUpFirstTarget(house, 78))
        assertNull(warmUpFirstTarget(house, 82))
        assertNull(warmUpFirstTarget(house.copy(direction = "cool"), 69))
        // A server from before warm-ups.
        assertNull(warmUpFirstTarget(HouseSnapshot(), 69))
    }
}
