package io.github.krikz.sensorio

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlin.math.roundToInt

/** Вход в журнал с главной: «Журнал: 2 дня, 21 спуск». */
@Composable
internal fun ToBook(now: State, open: () -> Unit) {
    if (now.journal.isEmpty() && now.gathering == null) return
    val words = if (now.journal.isEmpty()) "Журнал" else "Журнал: ${days(now.journal)}, ${descents(now.journal)}"
    Words(words, Sun, 17.sp, Modifier.clickable(role = Role.Button, onClick = open).padding(vertical = 6.dp))
}

/** Журнал: день за днём, у каждого — его спуски. Нажал на спуск — под ним его склон. */
@Composable
internal fun Book(now: State, hands: Hands) {
    Words("Журнал", Snow, 30.sp, weight = FontWeight.Bold)
    if (now.journal.size > 1) Words("${days(now.journal)}, ${descents(now.journal)}${seen(now.journal)}", Mist, 17.sp)
    now.gathering?.let { (at, all) -> Words("Слушаю прежние записи: $at из $all", Mist, 16.sp) }
    now.journal.forEach { day ->
        Column(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(Plate).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Words(named(day.date, LocalDate.now()), Snow, 19.sp, weight = FontWeight.Bold)
            Words(descents(listOf(day)) + seen(listOf(day)), Snow, 16.sp)
            Lines(day, now, hands.look)
            val records = now.records.filter { it.startsWith("${day.date}") }
            if (records.isNotEmpty()) {
                Words("Отправить записи", Sun, 16.sp, Modifier.clickable(role = Role.Button) { hands.share(records) }.padding(vertical = 6.dp))
            }
        }
    }
}

/**
 * Спуски дня, последний сверху: «3. 13:40 — 198 поворотов за 8 минут, 570 м вниз, до 57 км/ч, восьмёрка 41 из 60». Оттачивал одно и то же не раз — видно,
 * растёт ли: «Восьмёрка: 4 → 5 → 7 из десяти».
 */
@Composable
internal fun Lines(day: Day, now: State, look: (Descent) -> Unit) {
    day.progress()?.let { (drill, tens) ->
        val name = drill.title.replaceFirstChar { it.uppercase() }
        Words("$name: ${tens.joinToString(" → ")} из десяти", if (tens.last() > tens.first()) Grass else Sun, 17.sp)
    }
    day.descents.withIndex().reversed().forEach { (number, one) ->
        val began = Instant.ofEpochMilli(one.fromMs).atZone(ZoneId.systemDefault()).format(DateTimeFormatter.ofPattern("H:mm"))
        val minutes = ((one.toMs - one.fromMs) / 60_000f).roundToInt().coerceAtLeast(1)
        val seen = (if (one.drop > 0) ", ${one.drop} м вниз" else "") + if (one.fastest > 0) ", до ${one.fastest} км/ч" else ""
        val worked = one.drilled?.run { ", ${drill.title} $good из $judged" }.orEmpty()
        val words = "${number + 1}. $began — ${turns(one.turns)} за ${counted(minutes, "минуту", "минуты", "минут")}$seen$worked"
        Words(words, Mist, 16.sp, Modifier.fillMaxWidth().clickable(role = Role.Button) { look(one) }.padding(vertical = 3.dp))
        if (now.looked == one) now.report?.let { Summary(it) }
    }
}

internal fun turns(count: Int) = counted(count, "поворот", "поворота", "поворотов")

private fun days(all: List<Day>) = counted(all.size, "день", "дня", "дней")

private fun descents(all: List<Day>) = counted(all.sumOf { it.descents.size }, "спуск", "спуска", "спусков")

/** «, 1204 поворота, 9,3 км вниз, до 57 км/ч»; высоты и скорости не видели — без них. */
internal fun seen(all: List<Day>): String {
    val (drop, fastest) = all.sumOf { it.drop } to all.maxOf { it.fastest }
    return ", ${turns(all.sumOf { it.turns })}" + (if (drop > 0) ", ${way(drop.toFloat())} вниз" else "") + if (fastest > 0) ", до $fastest км/ч" else ""
}

/** «Сегодня, 2 января», «Пятница, 1 января»; прошлогоднее — с годом. */
internal fun named(date: LocalDate, today: LocalDate): String {
    fun told(pattern: String) = date.format(DateTimeFormatter.ofPattern(pattern, Locale.forLanguageTag("ru")))
    val day = told(if (date.year == today.year) "d MMMM" else "d MMMM yyyy")
    return (if (date == today) "Сегодня" else told("EEEE").replaceFirstChar { it.uppercase() }) + ", $day"
}
