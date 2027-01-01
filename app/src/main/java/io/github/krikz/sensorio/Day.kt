package io.github.krikz.sensorio

import java.time.LocalDate
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** Что оттачивал: о скольких дугах тренер судил и в скольких вышло. */
data class Drilled(val drill: Drill, val judged: Int, val good: Int) {
    /** Ещё кусок того же спуска. Взялся за другое — прежний счёт был не о том. */
    fun and(next: Drilled?): Drilled = when {
        next == null -> this
        next.drill == drill -> Drilled(drill, judged + next.judged, good + next.good)
        else -> next
    }
}

/**
 * Спуск — или его кусок до остановки: когда начался и кончился, мс от 1970 года, и сколько в нём поворотов. Видели его спутники — ещё и на
 * каких высотах, м, и как быстро, км/ч.
 */
data class Descent(
    val fromMs: Long,
    val toMs: Long,
    val turns: Int,
    val high: IntRange = IntRange.EMPTY,
    val fastest: Int = 0,
    val drilled: Drilled? = null,
) {
    /** На сколько метров вниз; не видели — ноль. */
    val drop: Int get() = if (high.isEmpty()) 0 else high.last - high.first

    /** Поехал дальше: [next] — следующий кусок. */
    fun and(next: Descent): Descent {
        val both = if (high.isEmpty()) next.high else if (next.high.isEmpty()) high else
            min(high.first, next.high.first)..max(high.last, next.high.last)
        val worked = drilled?.and(next.drilled) ?: next.drilled
        return Descent(fromMs, next.toMs, turns + next.turns, both, max(fastest, next.fastest), worked)
    }
}

/**
 * Спуски одного дня: переживают и «Стоп», и перезапуск. Спуск — от подъёмника до подъёмника, как в ядре: постоял посреди горы или нажал
 * «Стоп» и поехал дальше — он всё тот же. [open] — последний, может быть, ещё не кончился.
 */
data class Day(val date: LocalDate, val descents: List<Descent> = emptyList(), val open: Boolean = false) {
    /** Сколько спусков было до нынешнего: следующий номер скажет ядро. */
    val done: Int get() = if (open) descents.size - 1 else descents.size
    val turns: Int get() = descents.sumOf { it.turns }
    val drop: Int get() = descents.sumOf { it.drop }

    /** Как от спуска к спуску шло то, что он оттачивал последним, — сколько дуг из десяти. Спуск, где судили меньше восьми, — не показатель. */
    fun progress(): Pair<Drill, List<Int>>? {
        val told = descents.mapNotNull { it.drilled }.filter { it.judged >= ENOUGH }
        val drill = told.lastOrNull()?.drill ?: return null
        val tens = told.filter { it.drill == drill }.map { (10f * it.good / it.judged).roundToInt() }
        return (drill to tens).takeIf { tens.size > 1 }
    }

    /** Проехал ещё кусок — сегодня, если [today] не сменилось. */
    fun rode(piece: Descent, today: LocalDate): Day {
        val day = on(today)
        val last = day.descents.lastOrNull()?.takeIf { day.open && piece.fromMs - it.toMs < LIFT_MS }
        val descents = if (last == null) day.descents + piece else day.descents.dropLast(1) + last.and(piece)
        return Day(today, descents, open = true)
    }

    /** Он уже на подъёмнике. */
    fun lifted(): Day = copy(open = false)

    /** Вчерашнее сегодня ни к чему. */
    fun on(today: LocalDate): Day = if (date == today) this else Day(today)

    /** Одной строкой, чтобы сохранить. */
    fun saved(): String =
        (listOf("$date $open") + descents.map { one ->
            val worked = one.drilled?.run { " ${drill.ordinal} $judged $good" }.orEmpty()
            one.run { "$fromMs $toMs $turns ${high.first} ${high.last} $fastest" } + worked
        }).joinToString("\n")

    companion object {
        /** Не ехал столько — был на подъёмнике, мс: `LIFT_US` в ядре. */
        private const val LIFT_MS = 240_000L
        private const val ENOUGH = 8

        /** Сохранённое, если оно сегодняшнее и целое. */
        fun read(saved: String?, today: LocalDate): Day = runCatching {
            val rows = saved.orEmpty().lines().map { it.split(" ") }
            val descents = rows.drop(1).map { row ->
                val (low, top, fastest) = row.drop(3).map { it.toInt() }.ifEmpty { listOf(1, 0, 0) } // прежние версии писали только повороты
                val worked = row.drop(6).map { it.toInt() }.takeIf { it.size == 3 }?.let { (drill, judged, good) ->
                    Drilled(Drill.entries[drill], judged, good)
                }
                Descent(row[0].toLong(), row[1].toLong(), row[2].toInt(), low..top, fastest, worked)
            }
            Day(LocalDate.parse(rows[0][0]), descents, rows[0][1].toBoolean()).on(today)
        }.getOrDefault(Day(today))
    }
}

/** «1 спуск, 2 спуска, 5 спусков». */
fun counted(count: Int, one: String, few: String, many: String): String = "$count " + when {
    count % 100 in 11..14 -> many
    count % 10 == 1 -> one
    count % 10 in 2..4 -> few
    else -> many
}
