package io.github.krikz.sensorio

import android.content.Context
import android.location.Location
import java.io.BufferedReader
import java.io.File
import java.io.FilterInputStream
import java.io.FilterOutputStream
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.io.Writer
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter
import java.util.zip.GZIPInputStream
import java.util.zip.GZIPOutputStream
import kotlin.math.roundToInt

/**
 * Запись тренировки: по ней ядро и доводят. Строка — вид, время в микросекундах и дальше по виду:
 * `S` — отсчёт телефона (место, гироскоп, акселерометр), `B` — давление воздуха, гПа, `P` — пакет датчика (место, байты),
 * `L` — где человек, если он включил карту спуска (широта, долгота, высота, м, скорость, м/с, курс, °, точность и точность высоты, м),
 * `C` — началась примерка, `fit`, или дорога, `go`, и кто при этом надет, `E` — что ядро на это ответило, `N` — приложение неслышно
 * прозвучало и почему, [Hush], `V` — заряд телефона, %, раз в пять минут, `D` — что оттачивает, [Drill], `T` — какой вид поворотов попросили
 * показать, [Show]; показал всё — `done`.
 *
 * День катания — мегабайт тридцать, а бот в Телеграме берёт файлы до двадцати. Поэтому запись идёт частями, и каждая
 * читается сама по себе: начинается с того же, на чём кончилась прошлая.
 */
class Recorder(context: Context, private val head: String, private val part: Long = 15_000_000, private val room: Long = 1_000_000_000) {
    /** Части по порядку. */
    val files = mutableListOf<File>()
    private val folder = folder(context).apply { mkdirs() }

    /** Имя записи — время, когда её начали. */
    val stamp: String = LocalDateTime.now().format(DateTimeFormatter.ofPattern(STAMP))
    private lateinit var file: Counted
    private lateinit var out: Writer
    private var going = ""
    private var drill: Drill? = null
    private var showing: String? = null
    private var savedUs = 0L

    init {
        next()
    }

    fun sample(atUs: Long, place: Place, gyro: FloatArray, accel: FloatArray) {
        // тише собственного шума датчика: 0,001 рад/с и 0,01 м/с²
        fun rounded(values: FloatArray, scale: Float) = values.take(3).joinToString(",") { "${(it * scale).roundToInt() / scale}" }
        row('S', atUs, "${place.ordinal},${rounded(gyro, 1000f)},${rounded(accel, 100f)}")
    }

    fun pressure(atUs: Long, hpa: Float) = row('B', atUs, "$hpa")

    fun spot(atUs: Long, spot: Location) {
        fun tenths(value: Number) = (value.toDouble() * 10).roundToInt() / 10.0
        val close = if (spot.hasVerticalAccuracy()) tenths(spot.verticalAccuracyMeters) else ""
        val numbers = listOf(tenths(spot.altitude), tenths(spot.speed), tenths(spot.bearing), tenths(spot.accuracy), close)
        row('L', atUs, "${spot.latitude},${spot.longitude},${numbers.joinToString(",")}")
    }

    fun packet(atUs: Long, place: Place, bytes: ByteArray) =
        row('P', atUs, "${place.ordinal}," + bytes.joinToString("") { "%02x".format(it) })

    fun began(atUs: Long, what: String) {
        going = what
        row('C', atUs, what)
    }

    fun drilled(atUs: Long, now: Drill) {
        drill = now
        row('D', atUs, "$now")
    }

    /** Дальше — примеры этого вида; `null` — примеры кончились. */
    fun shown(atUs: Long, kind: Kind?) {
        showing = kind?.name
        row('T', atUs, showing ?: "done")
    }

    fun event(atUs: Long, line: String) = row('E', atUs, line)

    fun hushed(atUs: Long, why: Hush) = row('N', atUs, "$why")

    fun charge(atUs: Long, percent: Int) = row('V', atUs, "$percent")

    fun close() = out.close()

    private fun row(kind: Char, atUs: Long, rest: String) {
        if (file.bytes > part) {
            next()
            drill?.let { out.write("D,$atUs,$it\n") }
            out.write("C,$atUs,$going\n")
            showing?.let { out.write("T,$atUs,$it\n") }
        }
        out.write("$kind,$atUs,$rest\n")
        if (atUs - savedUs > SAVE_US) { // убьют приложение посреди дня — пропадут секунды, а не запись
            out.flush()
            savedUs = atUs
        }
    }

    private fun next() {
        if (files.isNotEmpty()) out.close()
        // спуски — в журнале, а по записи ещё рисуют склон и учат тренера: держим, сколько поместится, день — мегабайт тридцать
        var whole = 0L
        folder.listFiles().orEmpty().sortedDescending().forEach { old ->
            whole += old.length()
            if (whole > room) old.delete()
        }
        files += File(folder, stamp + (if (files.isEmpty()) "" else "_${files.size + 1}") + KIND)
        file = Counted(files.last().outputStream())
        out = GZIPOutputStream(file, 1 shl 16, true).bufferedWriter()
        out.write("# sensorio 1, $head\n")
    }

    /** Сколько байт уже легло в файл. */
    private class Counted(to: OutputStream) : FilterOutputStream(to) {
        var bytes = 0L
            private set

        override fun write(byte: Int) {
            out.write(byte)
            bytes++
        }

        override fun write(from: ByteArray, at: Int, count: Int) {
            out.write(from, at, count)
            bytes += count
        }
    }

    /** Испортилось — значит, кончилось. Читает понемногу: вместе с обрывом пропадает всё, что распаковали за тот же раз. */
    private class Whole(from: InputStream) : FilterInputStream(from) {
        override fun read(to: ByteArray, at: Int, count: Int): Int = try {
            super.read(to, at, minOf(count, 512))
        } catch (_: IOException) {
            -1
        }
    }

    companion object {
        private const val SAVE_US = 10_000_000L
        const val STAMP = "yyyy-MM-dd_HH-mm-ss"
        const val KIND = ".csv.gz"

        fun folder(context: Context) = File(context.filesDir, "records")

        /** Всё, что лежит в телефоне, по порядку: имя начинается со дня. */
        fun all(context: Context): List<String> = folder(context).list().orEmpty().filter { it.endsWith(KIND) }
            .sortedWith(compareBy({ it.take(STAMP.length) }, { it.length }, { it })) // вторая часть раньше десятой

        /** Последняя запись, по частям: отправить её можно и назавтра. */
        fun last(context: Context): List<String> {
            val names = all(context)
            val latest = names.lastOrNull()?.take(STAMP.length) ?: return emptyList()
            return names.filter { it.startsWith(latest) }
        }

        /** Прочесть запись — докуда она цела: телефон погас посреди дня, и вместо хвоста у неё обрыв или нули. */
        fun open(stream: InputStream): BufferedReader = Whole(GZIPInputStream(stream, 1 shl 16)).bufferedReader()

        fun bytes(hex: String) = ByteArray(hex.length / 2) { at -> hex.substring(at * 2, at * 2 + 2).toInt(16).toByte() }
    }
}
