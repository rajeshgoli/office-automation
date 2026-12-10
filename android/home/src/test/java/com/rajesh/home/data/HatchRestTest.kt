package com.rajesh.home.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class HatchRestTest {
    @Test
    fun goodnightIsYellowAtFortyFivePercentWithNoSound() {
        assertEquals(
            listOf("SI01", "SCFFB40072", "SN00", "SV00"),
            HatchRest.commandsFor(NightlightState.GOODNIGHT),
        )
    }

    @Test
    fun offStopsTheSoundToo() {
        val commands = HatchRest.commandsFor(NightlightState(on = false, sound = 7, volume = 50))
        assertEquals("SI00", commands[0])
        assertEquals("SN00", commands[2])
    }

    @Test
    fun readsTheTaggedFeedback() {
        // T + 4 time bytes, C r g b brightness, S track volume, P power.
        val bytes = byteArrayOf(
            0x54, 1, 2, 3, 4,
            0x43, 0xFF.toByte(), 0xB4.toByte(), 0x00, 0x72,
            0x53, 0x07, 0x80.toByte(),
            0x50, 0x01,
        )
        val state = HatchRest.parseFeedback(bytes)!!
        assertTrue(state.on)
        assertEquals(255, state.red)
        assertEquals(180, state.green)
        assertEquals(0, state.blue)
        assertEquals(45, state.brightness)
        assertEquals(7, state.sound)
        assertEquals(50, state.volume)
        assertFalse(state.muted)
    }

    @Test
    fun powerFlagsInTheHighBitsMeanOff() {
        val bytes = byteArrayOf(0x43, 0, 0, 0, 0, 0x50, 0xC1.toByte())
        assertFalse(HatchRest.parseFeedback(bytes)!!.on)
        assertNull(HatchRest.parseFeedback(byteArrayOf(0x50, 0x01)))
    }

    @Test
    fun recognisesAHatchByNameOrService() {
        assertTrue(HatchRest.looksLikeHatch("Hatch Rest", "AA:BB:CC:DD:EE:FF", emptyList()))
        assertTrue(HatchRest.looksLikeHatch("Rest", "AA:BB:CC:DD:EE:FF", emptyList()))
        assertTrue(HatchRest.looksLikeHatch(null, "AA:BB:CC:DD:EE:FF", listOf(HatchRest.ADVERTISING_SERVICE)))
        assertFalse(HatchRest.looksLikeHatch("Pixel Buds", "AA:BB:CC:DD:EE:FF", emptyList()))
        assertFalse(HatchRest.looksLikeHatch("Forest TV", "AA:BB:CC:DD:EE:FF", emptyList()))
    }
}
