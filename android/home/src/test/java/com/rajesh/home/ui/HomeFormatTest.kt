package com.rajesh.home.ui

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
}
