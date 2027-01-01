package io.github.krikz.sensorio

import kotlin.math.PI
import kotlin.math.abs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SlopeTest {
    /** Двадцать минут раз в секунду: стоит минуту, едет под гору на юг — десять метров пути и два вниз за секунду, — и стоит. */
    private fun track(southward: Double = -1.0, seconds: Int = 200) = Track().apply {
        for (second in 0..1200) {
            val rode = (second - 60).coerceIn(0, seconds)
            val speed = if (second in 60..60 + seconds) 10f else 0f
            passed(second * 1_000_000L, 43 + southward * rode * 10 / 111_194.9, 40.0, 2200f - 2 * rode, 5f, speed)
        }
    }

    @Test
    fun aDescentIsCutOutByTime() {
        val slope = track().between(55_000_000, 265_000_000)!!
        assertEquals(400f, slope.drop, 1f)
        assertEquals(2000f, slope.metres, 5f)
        assertEquals("Путь 2,0 км, до 36 км/ч", slope.told())
        assertTrue("${slope.spots.size}", slope.spots.size in 100..242)
        assertEquals(55_000_000, slope.spots.first().atUs)
        assertEquals(265_000_000, slope.spots.last().atUs)
    }

    @Test
    fun aJumpIsMarkedWhereItWas() {
        val track = track().apply { listOf(20, 100, 180).forEach { jumped(it * 1_000_000L) } } // первый — ещё до спуска
        val slope = track.between(55_000_000, 265_000_000)!!
        assertEquals(listOf(400f, 1200f), slope.jumps.map { -slope.spots[it].north }.map { Math.round(it / 50) * 50f })
        assertEquals("Путь 2,0 км, до 36 км/ч; флажок — прыжок", slope.told())
    }

    @Test
    fun whereNobodyRodeThereIsNothingToSee() {
        assertNull(track().between(0, 50_000_000)) // стоял
        assertNull(track().between(2_000_000_000, 3_000_000_000))
        val silent = Track().apply { repeat(99) { passed(it * 1_000_000L, 43 + it * 1e-4, 40.0, 2000f - it, 5f, Float.NaN) } }
        assertEquals("Путь 1,1 км", silent.between(0, 99_000_000)!!.told()) // скорости телефон не знает
        val lost = Track().apply { repeat(99) { passed(it * 1_000_000L, 43 + it * 1e-4, 40.0, Float.NaN, 5f, 9f) } }
        assertNull(lost.between(0, 99_000_000)) // спутники не говорят высоты
    }

    /** Куда бы ни вёл склон, старт — вверху и далеко, финиш — внизу и близко; повернул на пол-оборота — наоборот. */
    @Test
    fun theSlopeIsSeenFromBelow() {
        for (southward in listOf(-1.0, 1.0)) {
            val slope = track(southward).between(55_000_000, 265_000_000)!!
            val (here, there) = slope.seen(0f) to slope.seen(PI.toFloat())
            assertTrue(here.first().deep > 0.8 && here.last().deep < -0.8)
            assertTrue(here.first().y < here.last().y - 0.9)
            assertTrue(there.first().deep < -0.8 && there.last().deep > 0.8)
            here.zip(there).forEach { (one, other) -> assertEquals(one.x, -other.x, 1e-3f) }
        }
    }

    /** Занавес висит вниз, а картинка не вылезает за свой край, как её ни крути. */
    @Test
    fun itFitsFromEverySide() {
        val slope = track().between(55_000_000, 265_000_000)!!
        for (step in 0..15) {
            slope.seen(step * PI.toFloat() / 8).forEach {
                assertTrue(it.floor > it.y)
                assertTrue("$it", abs(it.x) <= 1.001f && it.y >= -slope.tall / 2 - 1e-3f && it.floor <= slope.tall / 2 + 1e-3f)
            }
        }
    }
}
