package io.github.krikz.sensorio

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ShowTest {
    private fun Show.ride(arcs: Int, good: Boolean? = true) = (1..arcs).mapNotNull { turned(good) }

    @Test
    fun asksForEveryKindOneByOne() {
        val show = Show()
        show.ride(5, null) // первые дуги ядро ещё присматривается
        assertEquals(listOf(Show.DONE), show.ride(9)) // проскочил лишних две — не беда
        assertEquals(listOf("Вижу, встаёшь.", Kind.Down.ask), show.stood())
        assertEquals(listOf(Show.DONE), show.ride(12))
        assertEquals(listOf("Вижу, приседаешь.", Kind.Carve.ask), show.stood())
        assertEquals(listOf(Show.DONE), show.ride(12, false)) // о карвинге судить не берётся
        assertEquals(listOf(Kind.Eight.ask), show.stood())
        assertEquals(listOf(Show.DONE), show.ride(12, null)) // а о восьмёрке — ещё не умеет
        assertEquals(listOf(Show.THANKS), show.stood())
        assertNull(show.kind)
    }

    @Test
    fun whatTheCoreDidNotRecogniseIsAskedForOnceMore() {
        val show = Show()
        show.ride(4)
        show.ride(8, false)
        assertEquals(listOf(Kind.Up.again), show.stood())
        assertEquals(Kind.Up, show.kind)
        show.ride(10, false)
        assertEquals(listOf(Kind.Down.ask), show.stood()) // и так не разглядел — дальше
        show.ride(10, false)
        assertEquals(listOf(Kind.Down.again), show.stood())
    }

    @Test
    fun whenTheKneeCannotBeSeenNobodyIsBlamed() {
        val show = Show()
        show.ride(12, null)
        assertEquals(listOf(Kind.Down.ask), show.stood())
    }

    @Test
    fun tooFewArcsAreAskedForAgainAndAddUp() {
        val show = Show()
        show.ride(4)
        assertEquals(listOf(Show.MORE), show.stood())
        assertEquals(Kind.Up, show.kind)
        assertEquals(listOf(Show.DONE), show.ride(8))
        assertEquals(listOf(Kind.Up.seen, Kind.Down.ask), show.stood())
    }

    @Test
    fun anArcOrTwoTheCoreMissedIsNoReasonToAskAgain() {
        val show = Show()
        show.ride(8)
        assertEquals(Kind.Down.ask, show.stood().last())
    }
}
