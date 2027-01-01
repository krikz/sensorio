package io.github.krikz.sensorio

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ShowTest {
    private fun Show.ride(arcs: Int) = (1..arcs).mapNotNull { turned() }

    @Test
    fun asksForThreeKindsOneByOne() {
        val show = Show()
        assertEquals(listOf(Show.DONE), show.ride(12)) // проскочил лишних две — не беда
        assertEquals(Kind.Down.ask, show.stood())
        assertEquals(listOf(Show.DONE), show.ride(10))
        assertEquals(Kind.Carve.ask, show.stood())
        assertEquals(listOf(Show.DONE), show.ride(10))
        assertEquals(Show.THANKS, show.stood())
        assertNull(show.kind)
    }

    @Test
    fun tooFewArcsAreAskedForAgainAndAddUp() {
        val show = Show()
        show.ride(4)
        assertEquals(Show.MORE, show.stood())
        assertEquals(Kind.Up, show.kind)
        assertEquals(listOf(Show.DONE), show.ride(6))
        assertEquals(Kind.Down.ask, show.stood())
    }

    @Test
    fun anArcOrTwoTheCoreMissedIsNoReasonToAskAgain() {
        val show = Show()
        show.ride(8)
        assertEquals(Kind.Down.ask, show.stood())
    }
}
