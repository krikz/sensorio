package io.github.krikz.sensorio

import java.time.LocalDate
import org.junit.Assert.assertEquals
import org.junit.Test

class DayTest {
    private val today = LocalDate.of(2027, 1, 1)
    private fun minute(minute: Int) = minute * 60_000L
    private fun Day.rode(from: Int, to: Int, turns: Int) = rode(Descent(minute(from), minute(to), turns), today)

    @Test
    fun aStopHalfwayIsTheSameDescent() {
        val day = Day(today).rode(0, 2, 30).rode(3, 5, 20).rode(8, 9, 10) // стоял минуту, потом три
        assertEquals(listOf(Descent(minute(0), minute(9), 60)), day.descents)
        assertEquals(0, day.done)
    }

    @Test
    fun afterTheLiftItIsAnotherOne() {
        val day = Day(today).rode(0, 2, 30).rode(12, 14, 20)
        assertEquals(listOf(30, 20), day.descents.map { it.turns })
        assertEquals(1, day.done)
        assertEquals(50, day.turns)
        // короткий подъёмник: четырёх минут не прошло, но ядро видело, как он поднялся
        val short = Day(today).rode(0, 2, 30).lifted().rode(4, 6, 20)
        assertEquals(2, short.descents.size)
        assertEquals(1, short.done)
    }

    /** Что видели спутники: между кусками он сползал, и это тоже вниз. */
    @Test
    fun theMetresAddUp() {
        val pieces = listOf(Descent(minute(0), minute(2), 30, 2000..2250, 40), Descent(minute(3), minute(5), 20, 1670..1970, 57))
        val day = pieces.fold(Day(today)) { day, piece -> day.rode(piece, today) }.lifted().rode(20, 22, 10)
        assertEquals(listOf(Descent(minute(0), minute(5), 50, 1670..2250, 57), Descent(minute(20), minute(22), 10)), day.descents)
        assertEquals(580, day.drop)
        assertEquals(day, Day.parse(day.saved()))
        assertEquals(listOf(Descent(5, 9, 3)), Day.parse("$today true\n5 9 3")?.descents) // записано прежними версиями
        val drilled = Descent(5, 9, 30, 1670..1970, 57, Drilled(Drill.Up, 20, 4))
        assertEquals(listOf(drilled), Day.parse("$today true\n5 9 30 1670 1970 57 ${Drill.Up.ordinal} 20 4")?.descents)
    }

    /** Что оттачивал — видно по каждому спуску и от спуска к спуску. */
    @Test
    fun theDrillGrowsFromDescentToDescent() {
        fun Day.drilled(from: Int, drill: Drill, judged: Int, good: Int) =
            rode(Descent(minute(from), minute(from + 1), judged, drilled = Drilled(drill, judged, good)), today)
        val day = Day(today).drilled(0, Drill.Eight, 30, 10).drilled(2, Drill.Eight, 30, 14) // один спуск, с остановкой
            .drilled(20, Drill.Up, 40, 4)
            .drilled(40, Drill.Eight, 5, 5) // пяти дуг мало, чтобы судить
            .drilled(60, Drill.Eight, 50, 34)
        assertEquals(Drilled(Drill.Eight, 60, 24), day.descents[0].drilled)
        assertEquals(Drill.Eight to listOf(4, 7), day.progress())
        assertEquals(null, day.drilled(80, Drill.Up, 3, 3).copy(descents = day.descents.take(2)).progress()) // по разу
        assertEquals(day, Day.parse(day.saved()))
        assertEquals(null, Day(today).rode(0, 2, 30).progress())
        // посреди спуска взялся за другое — считается новое
        val changed = Day(today).drilled(0, Drill.Up, 30, 3).drilled(2, Drill.Down, 20, 9).rode(4, 5, 10)
        assertEquals(Drilled(Drill.Down, 20, 9), changed.descents.single().drilled)
    }

    @Test
    fun theDayOutlivesTheApp() {
        val day = Day(today).rode(0, 2, 30).rode(12, 14, 20)
        assertEquals(day, Day.parse(day.saved()))
        assertEquals(day.lifted(), Day.parse(day.lifted().saved()))
        assertEquals(1, day.rode(Descent(minute(1500), minute(1501), 5), today.plusDays(1)).descents.size)
        listOf(null, "", "мусор", "2027-01-01 true\n1 2").forEach { assertEquals(null, Day.parse(it)) }
    }

    @Test
    fun countingIsRussian() {
        val said = listOf(1, 2, 5, 11, 21, 104).map { counted(it, "спуск", "спуска", "спусков") }
        assertEquals(listOf("1 спуск", "2 спуска", "5 спусков", "11 спусков", "21 спуск", "104 спуска"), said)
    }
}
