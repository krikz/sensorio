package io.github.krikz.sensorio

import java.io.File
import java.io.IOException
import java.time.LocalDate

/**
 * Журнал: дни катания со всеми спусками, строка на спуск. Пишется сам, с каждым куском, и на диск ложится сразу: на морозе телефон гаснет
 * без предупреждения.
 */
class Journal(private val file: File) {
    /** Дни, свежий — первым. */
    var days: List<Day> = read()
        private set

    fun of(date: LocalDate): Day = days.find { it.date == date } ?: Day(date)

    /** Этот день — теперь такой. Пустому в журнале делать нечего. */
    fun keep(day: Day) {
        val rest = days.filter { it.date != day.date }
        days = (if (day.descents.isEmpty()) rest else rest + day).sortedByDescending { it.date }
        write()
    }

    private fun read(): List<Day> =
        if (file.exists()) file.readText().split("\n\n").mapNotNull(Day::parse).sortedByDescending { it.date } else emptyList()

    /** Сперва рядом, потом на место: погаснет посередине — цел прежний. */
    private fun write() {
        val fresh = File(file.path + ".new")
        try {
            fresh.outputStream().use { out ->
                out.write(days.joinToString("\n\n") { it.saved() }.toByteArray())
                out.fd.sync()
            }
            fresh.renameTo(file)
        } catch (_: IOException) { // места нет — не повод бросать тренировку
            fresh.delete()
        }
    }
}
