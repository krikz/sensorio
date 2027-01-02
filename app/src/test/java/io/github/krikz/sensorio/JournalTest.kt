package io.github.krikz.sensorio

import java.io.File
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.ZoneId
import java.util.zip.GZIPOutputStream
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class JournalTest {
    @get:Rule
    val home = TemporaryFolder()
    private val first = LocalDate.of(2027, 1, 1)
    private val second = first.plusDays(1)

    private fun minute(minute: Int) = minute * 60_000L
    private fun piece(from: Int, to: Int, turns: Int) = Descent(minute(from), minute(to), turns)
    private fun day(date: LocalDate, vararg turns: Int) =
        turns.foldIndexed(Day(date)) { at, day, count -> day.rode(piece(20 * at, 20 * at + 5, count), date).lifted() }

    @Test
    fun daysStayInTheJournal() {
        val file = File(home.root, "journal.txt")
        val journal = Journal(file)
        assertEquals(emptyList<Day>(), journal.days)
        journal.keep(day(first, 122, 240))
        journal.keep(day(second, 240))
        journal.keep(day(second, 240, 160)) // тот же день, новый спуск
        assertEquals(listOf(day(second, 240, 160), day(first, 122, 240)), journal.days)
        assertEquals(journal.days, Journal(file).days)
        assertEquals(400, Journal(file).of(second).turns)
        assertEquals(Day(first.minusDays(1)), journal.of(first.minusDays(1)))
        assertEquals(listOf("journal.txt"), home.root.list()!!.toList()) // рядом ничего не забыто
    }

    @Test
    fun aSpoiltPageIsNotTheEndOfTheBook() {
        val file = File(home.root, "journal.txt")
        file.writeText("${day(first, 30).saved()}\n\n2027-01-02 tr\n12 x\n\n${day(second, 50).saved()}")
        assertEquals(listOf(50, 30), Journal(file).days.map { it.turns })
    }

    /** Телефон погас посреди второй записи: журнал знал о ней не всё, а теперь прослушал. */
    @Test
    fun aRecordHeardAgainReplacesWhatWasKnown() {
        val known = day(first, 100).rode(piece(30, 31, 20), first) // спуск на полпути, и темнота
        val heard = Heard(minute(28), minute(45), listOf(piece(30, 32, 55), piece(33, 38, 70), null))
        val day = known.relearned(heard)
        assertEquals(listOf(piece(0, 5, 100), Descent(minute(30), minute(38), 125)), day.descents)
        assertEquals(false, day.open)
        assertEquals(day, day.relearned(heard)) // хоть сколько раз
        // потом он поехал ещё, и это никуда не делось
        val later = day.rode(piece(60, 65, 80), first)
        assertEquals(listOf(100, 125, 80), later.relearned(heard).descents.map { it.turns })
        assertEquals(true, later.relearned(heard).open)
        assertEquals(Day(first), Day(first).relearned(Heard(0, 5, emptyList()))) // ходил по посёлку
    }

    /** Спуск начался в одной записи, «Стоп», «Поехали» — и кончился в следующей. */
    @Test
    fun aDescentAcrossTwoRecordsIsOne() {
        val records = listOf(Heard(0, minute(6), listOf(piece(1, 5, 40))), Heard(minute(6), minute(20), listOf(piece(7, 9, 30), null)))
        val day = records.fold(Day(first)) { day, one -> day.relearned(one) }
        assertEquals(listOf(Descent(minute(1), minute(9), 70)), day.descents)
        assertEquals(day, records.fold(day) { day, one -> day.relearned(one) })
    }

    private fun record(name: String, rows: List<String>, spoilt: Boolean = false) = File(home.root, name).apply {
        outputStream().use { file ->
            val out = GZIPOutputStream(file, 1 shl 16, true)
            out.write((listOf("# sensorio 1, Board, левая впереди, 0.8.132") + rows).joinToString("\n", postfix = "\n").toByteArray())
            if (spoilt) {
                out.flush()
                file.write(ByteArray(36_000)) // телефон выключился: место под файл есть, а данных нет
            } else {
                out.close()
            }
        }
    }

    /** Место раз в секунду: сто метров на север и двадцать вниз за десять секунд. */
    private fun spots(from: Int, to: Int) =
        (from..to).map { "L,${5_000_000L + it * 1_000_000L},${43 + it * 0.00009},41.0,${2000 - 2 * it}.0,10.0,0.0,4.0,5.0" }

    @Test
    fun aRecordIsReadAsFarAsItGoes() {
        record("2027-01-01_12-00-00.csv.gz", listOf("C,5000000,go 0") + spots(0, 60), spoilt = true)
        record("2027-01-01_15-00-00.csv.gz", listOf("C,5000000,go 0") + spots(0, 5))
        record("2027-01-01_15-00-00_2.csv.gz", spots(6, 20))
        record("мусор.csv.gz", emptyList())
        val tapes = Tape.all(home.root)
        assertEquals(listOf("2027-01-01_12-00-00", "2027-01-01_15-00-00"), tapes.map { it.stamp })
        assertEquals(first, tapes[0].date)
        val (spoilt, whole) = tapes.map { tape -> buildList { tape.rows { kind, _, _ -> add(kind) } }.groupingBy { it }.eachCount() }
        assertEquals(mapOf('C' to 1, 'L' to 21), whole)
        assertTrue("$spoilt", spoilt.getValue('L') in 45..61) // пропали только последние строки
        record("2027-01-01_18-00-00.csv.gz", emptyList()).writeBytes(ByteArray(4_000)) // погас, едва начав
        Tape.all(home.root).last().rows { _, _, _ -> throw AssertionError() }

        val noon = LocalDateTime.of(2027, 1, 1, 12, 0).atZone(ZoneId.systemDefault()).toInstant().toEpochMilli()
        val slope = tapes[0].slope(noon + 10_000, noon + 40_000)!!
        assertEquals(60f, slope.drop, 0.1f)
        assertTrue("${slope.metres}", slope.metres in 295f..305f)
        assertEquals(40f, tapes[1].slope(noon, noon + 4 * 3_600_000L)!!.drop, 0.1f) // обе части
        assertNull(tapes[1].slope(noon, noon + 60_000))
    }

    @Test
    fun theDayIsNamedInRussian() {
        assertEquals("Сегодня, 2 января", named(second, second))
        assertEquals("Пятница, 1 января", named(first, second))
        assertEquals("Четверг, 31 декабря 2026", named(first.minusDays(1), second))
        assertEquals(", 362 поворота", seen(listOf(day(first, 122, 240))))
        val seen = Day(first).rode(Descent(0, minute(8), 240, 1670..2170, 57), first)
        assertEquals(", 480 поворотов, 1,0 км вниз, до 57 км/ч", seen(listOf(seen, seen)))
    }
}
