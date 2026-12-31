package io.github.krikz.sensorio

import android.content.ContextWrapper
import kotlin.random.Random
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class RecorderTest {
    @get:Rule
    val home = TemporaryFolder()
    private val phone = object : ContextWrapper(null) {
        override fun getFilesDir() = home.root
    }

    @Test
    fun aDayIsWrittenInPartsAndEachReadsOnItsOwn() {
        val dice = Random(5)
        val recorder = Recorder(phone, "Board, левая впереди, 0.5", part = 100_000)
        recorder.began(0, "go 62")
        repeat(60_000) { step ->
            recorder.sample(10_000L * step, Place.Chest, FloatArray(3) { dice.nextFloat() }, FloatArray(3) { 9f + dice.nextFloat() })
        }
        recorder.close()

        assertEquals(recorder.files.map { it.name }, Recorder.last(phone))
        val parts = recorder.files.map { file -> Recorder.open(file.inputStream()).use { it.readLines() } }
        assertTrue("частей ${parts.size}", parts.size in 4..15)
        parts.forEach { rows ->
            assertEquals("# sensorio 1, Board, левая впереди, 0.5", rows[0])
            assertTrue(rows[1], rows[1].startsWith("C,") && rows[1].endsWith(",go 62"))
        }
        val written = parts.flatten().filter { it.startsWith("S,") }
        assertEquals(List(60_000) { 10_000L * it }, written.map { it.split(",")[1].toLong() })
        assertTrue(written[0], Regex("S,0,5(,0\\.\\d{1,3}){3}(,9\\.\\d{1,2}){3}").matches(written[0]))
    }

    @Test
    fun aRecordIsNotLostWhenTheAppIsKilled() {
        assertEquals(emptyList<String>(), Recorder.last(phone))
        val recorder = Recorder(phone, "Board")
        repeat(6_000) { recorder.sample(10_000L * it, Place.Chest, floatArrayOf(0f, 0.5f, 0f), floatArrayOf(0f, 9.81f, 0f)) }
        // приложение убили: файл никто не закрыл, концовки у него нет
        val lines = Recorder.open(recorder.files.single().inputStream())
        val read = generateSequence { runCatching { lines.readLine() }.getOrNull() }.count { it.startsWith("S,") }
        assertTrue("прочлось $read из 6000", read > 4_900)
        assertEquals(1, Recorder.last(phone).size)
    }
}
