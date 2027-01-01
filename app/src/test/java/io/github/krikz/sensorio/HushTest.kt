package io.github.krikz.sensorio

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class HushTest {
    /** Полчаса с телефоном, который глушит датчики через [patienceMs] после последнего звука, а со звуком возвращает через 0,3 с. */
    private fun ride(patienceMs: Long, hushed: Boolean = true): Pair<Int, Long> {
        var (heardMs, soundedMs) = 0L to 0L
        var (sounds, longestMs) = 0 to 0L
        for (nowMs in 0L..1_800_000L step 100) {
            val sinceMs = nowMs - soundedMs
            if (sinceMs in 300..patienceMs) heardMs = nowMs
            longestMs = maxOf(longestMs, nowMs - heardMs)
            if (hushed && Hush.due(nowMs, heardMs, soundedMs) != null) {
                soundedMs = nowMs
                sounds++
            }
        }
        return sounds to longestMs
    }

    @Test
    fun aPhoneThatMutesSensorsAfterThreeMinutesNeverDoes() {
        assertTrue(ride(180_700, hushed = false).second > 1_000_000)
        val (sounds, longestMs) = ride(180_700)
        assertTrue("дыра $longestMs мс", longestMs <= 300)
        assertEquals(14, sounds)
    }

    @Test
    fun aStricterPhoneIsWokenAtOnce() {
        val (_, longestMs) = ride(60_000)
        assertTrue("дыра $longestMs мс", longestMs <= 1_000)
    }

    @Test
    fun whenItDoesNotHelpItDoesNotHurry() {
        val due = (0L..60_000L step 100).fold(emptyList<Long>()) { sounded, nowMs ->
            if (Hush.due(nowMs, heardMs = 0, soundedMs = sounded.lastOrNull() ?: 0) == Hush.Deaf) sounded + nowMs else sounded
        }
        assertEquals(11, due.size)
    }
}
