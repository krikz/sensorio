package io.github.krikz.sensorio

import java.io.File
import java.io.IOException
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import org.json.JSONObject

/** Что услышали в записи: с какого по какое время она, мс от 1970 года, и куски спусков по порядку; пусто — здесь он был на подъёмнике. */
data class Heard(val fromMs: Long, val toMs: Long, val pieces: List<Descent?>)

/**
 * Запись одной тренировки, по частям. По ней журнал узнаёт о спусках, которых сам не видел: о тех, что были до него, и о тех, посреди которых телефон
 * погас. Имя записи — время, когда её начали; дальше время считает сам телефон, с включения.
 */
class Tape(val stamp: String, private val parts: List<File>) {
    val beganMs = LocalDateTime.parse(stamp, STAMP).atZone(ZoneId.systemDefault()).toInstant().toEpochMilli()
    val date: LocalDate = LocalDateTime.parse(stamp, STAMP).toLocalDate()

    /** Прослушать нынешним ядром: что оно сказало бы сейчас. Приседания и пустая запись — `null`. */
    fun heard(): Heard? {
        val head = head() ?: return null
        val sport = Sport.entries.find { ", $it," in head } ?: return null
        if (sport == Sport.Squat) return null
        val core = Core.create(sport.ordinal, "правая впереди" !in head)
        try {
            return Ears(core).run {
                rows { kind, atUs, rest -> take(kind, atUs, rest) }
                done()
            }
        } finally {
            Core.free(core)
        }
    }

    /** Путь между этими временами, мс от 1970 года; со спутников не писали — `null`. */
    fun slope(fromMs: Long, toMs: Long): Slope? {
        val track = Track()
        var firstUs = -1L
        rows { kind, atUs, rest ->
            if (firstUs < 0) firstUs = atUs
            when (kind) {
                'L' -> track.passed(atUs, rest)
                'E' -> if (JUMP in rest) track.jumped(atUs - LANDED_US)
            }
        }
        fun us(ms: Long) = firstUs + (ms - beganMs) * 1000
        return track.between(us(fromMs), us(toMs))
    }

    private fun head(): String? = parts.firstOrNull()?.let { first ->
        try {
            Recorder.open(first.inputStream()).use { it.readLine() }
        } catch (_: IOException) {
            null
        }
    }

    /** Строки подряд — докуда читается: погас телефон, и хвоста у файла нет. */
    fun rows(each: (kind: Char, atUs: Long, rest: String) -> Unit) = parts.forEach { part ->
        try {
            Recorder.open(part.inputStream()).use { lines ->
                generateSequence { lines.readLine() }.forEach { line ->
                    val comma = line.indexOf(',', 2)
                    val atUs = if (comma < 0) null else line.substring(2, comma).toLongOrNull()
                    if (atUs != null) each(line[0], atUs, line.substring(comma + 1))
                }
            }
        } catch (_: IOException) {
            // дальше не читается
        }
    }

    /** Ядро, которому читают запись. */
    private inner class Ears(private val core: Long) {
        private val track = Track()
        private val pieces = mutableListOf<Descent?>()
        private var drill = Drill.All
        private var firstUs = -1L
        private var lastUs = 0L
        private var ranUs = 0L

        fun take(kind: Char, atUs: Long, rest: String) {
            if (firstUs < 0) firstUs = atUs
            lastUs = atUs
            when (kind) {
                'S' -> numbers(rest, 7)?.let { Core.moved(core, it[0].toInt(), atUs, it[1], it[2], it[3], it[4], it[5], it[6]) }
                'B' -> rest.toFloatOrNull()?.let { Core.pressed(core, atUs, it) }
                'L' -> {
                    track.passed(atUs, rest)
                    val told = rest.split(',').map { it.toFloatOrNull() ?: Float.NaN }
                    if (told.size == 7) Core.placed(core, atUs, told[2], told[6], told[3])
                }
                'P' -> {
                    val (place, hex) = rest.split(',', limit = 2).takeIf { it.size == 2 } ?: return
                    Core.packet(core, place.toIntOrNull() ?: return, Recorder.bytes(hex), atUs)
                }
                'D' -> drill = (Drill.entries.find { it.name == rest } ?: Drill.All).also { Core.drill(core, it.ordinal) }
                'C' -> began(rest)
            }
            if (atUs - ranUs < STEP_US) return
            ranUs = atUs
            Core.run(core, atUs)?.lines()?.forEach { told(it, stopped = false) }
        }

        fun done(): Heard? {
            if (firstUs < 0) return null
            Core.sumUp(core)?.lines()?.forEach { told(it, stopped = true) }
            return Heard(ms(firstUs), ms(lastUs), pieces)
        }

        private fun ms(us: Long) = beganMs + (us - firstUs) / 1000

        private fun began(rest: String) {
            val worn = rest.substringAfter(' ', "0").toIntOrNull() ?: 0
            if (rest.startsWith("fit")) Core.fit(core, worn) else if (rest.startsWith("go") || rest.startsWith("Going")) Core.go(core, worn)
        }

        /** [stopped] — это уже итог в конце записи: до подъёмника он, может быть, ещё не доехал. */
        private fun told(line: String, stopped: Boolean) {
            if (RUN in line) {
                val event = JSONObject(line)
                val slope = track.between(event.getLong("from_us"), event.getLong("to_us"))
                Descent.told(event, slope, Drilled.told(event, drill), ::ms)?.let { pieces += it }
            } else if (DESCENT in line && !stopped) {
                pieces += null
            }
        }
    }

    companion object {
        private val STAMP = DateTimeFormatter.ofPattern(Recorder.STAMP)
        private const val STEP_US = 100_000L
        private const val RUN = "\"is\":\"run\""
        private const val DESCENT = "\"is\":\"descent\""
        private const val JUMP = "\"is\":\"jump\""

        /** О прыжке ядро говорит не сразу: сперва смотрит, поехал ли он дальше. */
        const val LANDED_US = 2_250_000L

        /** Записи, которые лежат в телефоне, по порядку. Чужим файлам здесь взяться неоткуда, но имя может быть и не временем. */
        fun all(folder: File): List<Tape> = folder.listFiles().orEmpty().filter { it.name.endsWith(Recorder.KIND) }
            .groupBy { it.name.take(Recorder.STAMP.length) }.toSortedMap()
            .mapNotNull { (stamp, parts) ->
                runCatching { Tape(stamp, parts.sortedWith(compareBy({ it.name.length }, { it.name }))) }.getOrNull()
            }

        private fun Track.passed(atUs: Long, rest: String) {
            val told = rest.split(',')
            val (lat, lon) = (told[0].toDoubleOrNull() ?: return) to (told.getOrNull(1)?.toDoubleOrNull() ?: return)
            fun number(at: Int) = told.getOrNull(at)?.toFloatOrNull() ?: Float.NaN
            passed(atUs, lat, lon, number(2), number(6), number(3))
        }

        /** Столько чисел через запятую; их не столько или это не числа — `null`. */
        private fun numbers(rest: String, count: Int): FloatArray? {
            val told = FloatArray(count)
            var from = 0
            for (at in 0 until count) {
                val to = rest.indexOf(',', from).let { if (it < 0) rest.length else it }
                if ((to == rest.length) != (at == count - 1)) return null
                told[at] = rest.substring(from, to).toFloatOrNull() ?: return null
                from = to + 1
            }
            return told
        }
    }
}
