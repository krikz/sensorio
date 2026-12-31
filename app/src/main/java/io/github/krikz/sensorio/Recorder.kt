package io.github.krikz.sensorio

import android.content.Context
import java.io.BufferedReader
import java.io.File
import java.io.InputStream
import java.io.Writer
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter
import java.util.zip.GZIPInputStream
import java.util.zip.GZIPOutputStream

/**
 * Запись тренировки: по ней ядро и доводят. Строка — вид, время в микросекундах и дальше по виду:
 * `S` — отсчёт телефона (место, гироскоп, акселерометр), `B` — давление воздуха, гПа, `P` — пакет датчика (место, байты),
 * `C` — началась примерка, `fit`, или дорога, `go`, и кто при этом надет, `E` — что ядро на это ответило.
 */
class Recorder(context: Context, head: String) {
    val file: File
    private val out: Writer

    init {
        val folder = folder(context).apply { mkdirs() }
        // помним двадцать последних: час записи — мегабайт десять
        folder.listFiles().orEmpty().sortedDescending().drop(19).forEach { it.delete() }
        file = File(folder, LocalDateTime.now().format(DateTimeFormatter.ofPattern("yyyy-MM-dd_HH-mm-ss")) + ".csv.gz")
        out = GZIPOutputStream(file.outputStream(), 1 shl 16).bufferedWriter()
        out.write("# sensorio 1, $head\n")
    }

    fun sample(atUs: Long, place: Place, gyro: FloatArray, accel: FloatArray) {
        out.write("S,$atUs,${place.ordinal},${gyro[0]},${gyro[1]},${gyro[2]},${accel[0]},${accel[1]},${accel[2]}\n")
    }

    fun pressure(atUs: Long, hpa: Float) = out.write("B,$atUs,$hpa\n")

    fun packet(atUs: Long, place: Place, bytes: ByteArray) {
        out.write("P,$atUs,${place.ordinal},")
        bytes.forEach { byte ->
            out.write(HEX, (byte.toInt() shr 4 and 15), 1)
            out.write(HEX, (byte.toInt() and 15), 1)
        }
        out.write("\n")
    }

    fun began(atUs: Long, what: String) = out.write("C,$atUs,$what\n")

    fun event(atUs: Long, line: String) = out.write("E,$atUs,$line\n")

    fun close() = out.close()

    companion object {
        private const val HEX = "0123456789abcdef"

        fun folder(context: Context) = File(context.filesDir, "records")

        fun open(stream: InputStream): BufferedReader = GZIPInputStream(stream, 1 shl 16).bufferedReader()

        fun bytes(hex: String) = ByteArray(hex.length / 2) { at -> hex.substring(at * 2, at * 2 + 2).toInt(16).toByte() }
    }
}
