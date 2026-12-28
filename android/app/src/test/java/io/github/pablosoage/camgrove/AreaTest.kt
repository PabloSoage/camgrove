package io.github.pablosoage.camgrove

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AreaTest {
    @Test
    fun itIsDrawnInAnyDirection() {
        val area = Area(250, 200, 500, 800)
        // Also out of the picture.
        assertEquals(area, Area.between(0.25f, 0.2f, 0.75f, 1.4f))
        assertEquals(area, Area.between(0.75f, 1.4f, 0.25f, 0.2f))
        assertTrue(area.isSeen)
        assertFalse(Area.between(0.5f, 0.5f, 0.51f, 0.9f).isSeen)
    }
}
