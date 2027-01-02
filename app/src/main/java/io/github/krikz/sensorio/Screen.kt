package io.github.krikz.sensorio

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.roundToInt
import kotlin.math.sin

/** Что экран умеет просить. */
class Hands(
    val sport: (Sport) -> Unit,
    val front: (Boolean) -> Unit,
    val pocket: (Pocket) -> Unit,
    val drill: (Drill) -> Unit,
    val show: (Boolean) -> Unit,
    val mapped: (Boolean) -> Unit,
    val look: (Descent) -> Unit,
    val wear: (String, Place?) -> Unit,
    val update: (String) -> Unit,
    val check: (String) -> Unit,
    val checked: () -> Unit,
    val tell: (String) -> Unit,
    val search: (Boolean) -> Unit,
    val fit: () -> Unit,
    val go: () -> Unit,
    val stop: () -> Unit,
    val example: () -> Unit,
    val share: (List<String>) -> Unit,
    val renew: () -> Unit,
)

private val Ink = Color(0xFF0C1624)
private val Plate = Color(0xFF16253A)
private val Sun = Color(0xFFFFC832)
private val Grass = Color(0xFF38D682)
private val Berry = Color(0xFFFF5C50)
private val Snow = Color(0xFFF2F6FB)
private val Mist = Color(0xFF93A8C0)

@Composable
fun Screen(now: State, news: News, hands: Hands) {
    Column(Modifier.fillMaxSize().background(Ink).systemBarsPadding().padding(16.dp)) {
        Column(
            Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            when {
                now.check != null -> Checking(now.check, hands)
                now.stage == Stage.Idle -> {
                    news.fresh?.let { Renewal(it, news, hands.renew) }
                    Ready(now, hands)
                }
                else -> Going(now, hands)
            }
        }
        now.trouble?.let { Words(it, Berry, 17.sp, Modifier.padding(vertical = 8.dp)) }
        Buttons(now, hands)
    }
}

// ---------------------------------------------------------------------- перед стартом

/** Вышла новая версия: что в ней и кнопка. */
@Composable
private fun Renewal(fresh: Fresh, news: News, renew: () -> Unit) {
    Column(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(Plate).padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Words(fresh.news, Snow, 16.sp)
        val words = news.percent?.let { "Скачиваю… $it %" } ?: "Обновить до ${fresh.name}"
        Words(words, Sun, 19.sp, Modifier.clickable(role = Role.Button, onClick = renew).padding(vertical = 4.dp), FontWeight.Bold)
        news.trouble?.let { Words(it, Berry, 15.sp) }
    }
}

@Composable
private fun Ready(now: State, hands: Hands) {
    Words("Sensorio", Snow, 30.sp, weight = FontWeight.Bold)
    now.report?.let { Summary(it) }
    if (now.sport != Sport.Squat) Today(now.day, hands.look)
    if (now.record.isNotEmpty()) {
        Words("Отправить запись", Sun, 17.sp, Modifier.clickable(role = Role.Button) { hands.share(now.record) }.padding(vertical = 6.dp))
    }
    Choice(Sport.entries, now.sport, { it.title }, hands.sport)
    if (now.sport == Sport.Board) {
        Named("Впереди") { Choice(listOf(true, false), now.leftFront, { if (it) "левая" else "правая" }, hands.front) }
    }
    if (now.sport == Sport.Squat) {
        val pocket = if (now.pocket == Pocket.Hands) Pocket.Hands else Pocket.Hip
        Named("Телефон") { Choice(listOf(Pocket.Hip, Pocket.Hands), pocket, { it.title }, hands.pocket) }
    } else {
        Named("Телефон") {
            Choice(Pocket.entries, now.pocket, { it.title }, hands.pocket)
            if (now.sport == Sport.Board && now.pocket == Pocket.Chest && (now.show || now.drill.legs)) {
                Words("С груди ног не видно: положи телефон в карман штанов", Berry, 15.sp)
            }
        }
        if (now.sport == Sport.Board && now.pocket != Pocket.Hands) {
            Named("Оттачиваем") {
                Choice(Drill.entries, now.drill, { it.title }, hands.drill)
                if (now.drill.hint.isNotEmpty()) Words(now.drill.hint, Mist, 15.sp)
            }
            val kinds = "вверх, вниз, карвинг, восьмёрка"
            val asked = if (now.show) "Попрошу показать: $kinds. Не надо" else "Показать тренеру повороты: $kinds"
            Words(asked, Sun, 17.sp, Modifier.clickable(role = Role.Button) { hands.show(!now.show) }.padding(vertical = 6.dp))
        }
        val words = if (now.mapped) "Путь записываю, для карты спуска. Не надо" else "Записывать путь, для карты спуска"
        Words(words, Sun, 17.sp, Modifier.clickable(role = Role.Button) { hands.mapped(!now.mapped) }.padding(vertical = 6.dp))
        now.trip?.let { Words(told(it), Mist, 16.sp) }
    }
    Sensors(now, hands)
}

@Composable
private fun Sensors(now: State, hands: Hands) {
    Named("Датчики") {
        now.worn.forEach { one ->
            SensorRow(one, { hands.wear(one.address, it) }, { hands.check(one.address) }, { hands.update(one.address) })
        }
        val words = when {
            now.searching && now.worn.isEmpty() -> "Ищу… Пошевели датчик, чтобы он проснулся"
            now.searching -> "Хватит искать"
            else -> "Найти датчики"
        }
        Words(words, Sun, 17.sp, Modifier.clickable(role = Role.Button) { hands.search(!now.searching) }.padding(vertical = 6.dp))
        advice(now)?.let { Words(it, Mist, 15.sp) }
    }
}

/** Что подсказать про датчики: одинаковые с виду, и на всё тело их сначала не хватает. */
private fun advice(now: State): String? = when {
    now.worn.isEmpty() -> "Датчиков нет — ${if (now.sport == Sport.Squat) "приседания" else "повороты"} посчитает и сам телефон."
    now.searching && now.worn.any { it.place == null } -> "Буди по одному: появился — скажи, куда надет, и надевай."
    now.sensors.size in 1..4 -> when (now.sport) {
        Sport.Board -> "Мало датчиков — первый на доску, потом передняя нога: голень, бедро, и таз."
        Sport.Ski -> "Мало датчиков — начни с голеней, потом бёдра и таз."
        Sport.Squat -> "Мало датчиков — начни с одной ноги: голень, бедро, потом таз."
    }
    else -> null
}

@Composable
private fun SensorRow(one: Worn, wear: (Place?) -> Unit, check: () -> Unit, update: () -> Unit) {
    var open by remember { mutableStateOf(false) }
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(Plate)
            .clickable(role = Role.DropdownList) { open = true }.padding(12.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Words(one.name + (one.battery?.let { " · $it %" } ?: ""), Snow, 17.sp)
            one.trouble?.let { Words(it, Berry, 14.sp) }
            one.note?.let { Words(it, Mist, 14.sp) }
        }
        Words(one.place?.title ?: "куда надет?", if (one.place == null) Berry else Grass, 17.sp)
        DropdownMenu(open, { open = false }) {
            (Place.entries + null).forEach { place ->
                DropdownMenuItem({ Text(place?.title ?: "никуда") }, {
                    open = false
                    wear(place)
                })
            }
            DropdownMenuItem({ Text("проверить, цел ли") }, {
                open = false
                check()
            })
            if (one.plugged) {
                DropdownMenuItem({ Text("обновить прошивку") }, {
                    open = false
                    update()
                })
            }
        }
    }
}

@Composable
private fun Summary(report: Report) {
    Column(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(Plate).padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Words(report.say, Snow, 19.sp)
        report.slope?.let { Relief(it) }
        report.rows.forEach { Words(it, Mist, 16.sp) }
    }
}

/** Спуск в объёме: занавес от следа до низа, цвет — скорость, белая точка — старт, флажок — прыжок. Провёл пальцем вбок — повернул. */
@Composable
private fun Relief(slope: Slope) {
    var turn by remember(slope) { mutableFloatStateOf(0f) }
    val drag = Modifier.pointerInput(slope) {
        detectHorizontalDragGestures { change, moved ->
            change.consume()
            turn -= moved / size.width * PI.toFloat()
        }
    }
    Canvas(Modifier.fillMaxWidth().aspectRatio(WIDE / (slope.tall + WIDE - 2)).then(drag)) {
        val unit = size.width / WIDE
        fun at(x: Float, y: Float) = center + Offset(x * unit, y * unit)
        val seen = slope.seen(turn)
        val tones = slope.spots.map { tone(it.speed / slope.fastest.coerceAtLeast(1f)) }
        (1 until seen.size).sortedByDescending { seen[it].deep }.forEach { // дальнее — первым
            val (one, next) = seen[it - 1] to seen[it]
            val curtain = Path().apply {
                moveTo(at(one.x, one.y))
                listOf(at(next.x, next.y), at(next.x, next.floor), at(one.x, one.floor)).forEach(::lineTo)
                close()
            }
            drawPath(curtain, tones[it].copy(alpha = 0.22f))
            drawLine(tones[it], at(one.x, one.y), at(next.x, next.y), 4.dp.toPx(), StrokeCap.Round)
        }
        drawCircle(Snow, 6.dp.toPx(), at(seen.first().x, seen.first().y))
        slope.jumps.forEach {
            val foot = at(seen[it].x, seen[it].y)
            val flag = foot - Offset(0f, 18.dp.toPx())
            drawLine(Snow, foot, flag, 2.dp.toPx())
            drawCircle(Sun, 5.dp.toPx(), flag)
        }
    }
    Words(slope.told(), Mist, 16.sp)
}

private fun Path.moveTo(to: Offset) = moveTo(to.x, to.y)

private fun Path.lineTo(to: Offset) = lineTo(to.x, to.y)

/** Сколько радиусов пути помещается в ширину картинки: два и поля. */
private const val WIDE = 2.1f

/** Скорость цветом: тихо — синий, быстрее всего — красный. */
private fun tone(share: Float): Color {
    val tones = listOf(Color(0xFF4C8DFF), Grass, Sun, Berry)
    val at = share.coerceIn(0f, 1f) * (tones.size - 1)
    val from = at.toInt().coerceAtMost(tones.size - 2)
    return lerp(tones[from], tones[from + 1], at - from)
}

// ---------------------------------------------------------------------- проверка датчика

@Composable
private fun Checking(check: Check, hands: Hands) {
    Words("Проверка", Snow, 26.sp, weight = FontWeight.Bold)
    Words(check.name, Mist, 17.sp)
    val tone = when (check.well) {
        true -> Grass
        false -> Berry
        null -> Sun
    }
    Box(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(tone).padding(18.dp),
        contentAlignment = Alignment.Center,
    ) {
        Words(check.ask, if (check.well == false) Snow else Ink, 24.sp, weight = FontWeight.Bold, align = TextAlign.Center)
    }
    if (check.left.isNotEmpty()) {
        Words(check.left, Snow, 72.sp, Modifier.fillMaxWidth(), FontWeight.Bold, TextAlign.Center)
    }
    check.rows.forEach { (well, say) ->
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Words(if (well) "✓" else "✗", if (well) Grass else Berry, 18.sp, weight = FontWeight.Bold)
            Words(say, Snow, 17.sp)
        }
    }
    if (check.numbers.isNotEmpty()) {
        val letter = "${check.name}\n${check.rows.joinToString("\n") { it.second }}\n${check.numbers}"
        Words("Отправить замеры", Sun, 17.sp, Modifier.clickable(role = Role.Button) { hands.tell(letter) }.padding(vertical = 6.dp))
    }
}

// ---------------------------------------------------------------------- в деле

@Composable
private fun Going(now: State, hands: Hands) {
    if (now.example) Words("Пример: записанная поездка", Mist, 15.sp)
    val title = if (now.stage == Stage.Fitting) "Примерка" else now.sport.title
    Words(title, Snow, 26.sp, weight = FontWeight.Bold)
    if (now.figure.shank != null && now.figure.thigh != null) {
        Legs(now.figure)
    }
    Box(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(if (now.said.isEmpty()) Plate else Sun).padding(18.dp),
        contentAlignment = Alignment.Center,
    ) {
        val quiet = if (now.absent.isEmpty()) "Слушаю" else "Подключаю датчики"
        Words(now.said.ifEmpty { quiet }, if (now.said.isEmpty()) Mist else Ink, 24.sp, weight = FontWeight.Bold, align = TextAlign.Center)
    }
    if (now.absent.isNotEmpty()) Words("Жду: " + now.absent.joinToString { it.title }, Mist, 17.sp)
    if (now.mapped && !now.example && now.sport != Sport.Squat) Words(now.trip?.let(::told) ?: "Ищу спутники…", Mist, 17.sp)
    when {
        now.stage == Stage.Fitting -> Unit
        now.sport == Sport.Squat -> Words("${now.reps}", Snow, 120.sp, Modifier.fillMaxWidth(), FontWeight.Bold, TextAlign.Center)
        now.turns.isNotEmpty() -> Rhythm(now.turns)
        now.report == null -> Words("Поворотов пока нет. Убери телефон в карман и поезжай.", Mist, 16.sp)
    }
    now.report?.let { Summary(it) }
    if (now.sport != Sport.Squat && !now.example) Today(now.day, hands.look)
}

/**
 * Спуски за сегодня, последний сверху: «3. 13:40 — 198 поворотов за 8 минут, 570 м вниз, до 57 км/ч, восьмёрка 41 из 60». Нажал — увидел его
 * склон. Оттачивал одно и то же не раз — видно, растёт ли: «Восьмёрка: 4 → 5 → 7 из десяти».
 */
@Composable
private fun Today(day: Day, look: (Descent) -> Unit) {
    if (day.date != LocalDate.now() || day.descents.isEmpty()) return
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        val descents = counted(day.descents.size, "спуск", "спуска", "спусков")
        val down = if (day.drop > 0) ", ${way(day.drop.toFloat())} вниз" else ""
        Words("Сегодня: $descents, ${turns(day.turns)}$down", Snow, 18.sp, weight = FontWeight.Bold)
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
        }
    }
}

private fun turns(count: Int) = counted(count, "поворот", "поворота", "поворотов")

/** «Путь 1,2 км, быстрее всего — 34 км/ч». */
private fun told(trip: Trip) = "Путь ${way(trip.metres)}, быстрее всего — ${(trip.fastest * 3.6f).toInt()} км/ч"

/** Повороты, последний сверху: сколько длился каждый. Ровный ритм — полоски одной длины. */
@Composable
private fun Rhythm(turns: List<TurnRow>) {
    val longest = turns.maxOf { it.seconds }
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        turns.asReversed().forEach { turn ->
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Bar(turn.takeIf { it.left }, longest, Alignment.CenterEnd, Modifier.weight(1f))
                Spacer(Modifier.width(6.dp))
                Bar(turn.takeIf { !it.left }, longest, Alignment.CenterStart, Modifier.weight(1f))
            }
        }
    }
}

@Composable
private fun Bar(turn: TurnRow?, longest: Float, side: Alignment, modifier: Modifier) {
    Box(modifier, contentAlignment = side) {
        if (turn != null) {
            val tone = if (turn.left) Sun else Grass
            Box(Modifier.fillMaxWidth(0.3f + 0.7f * turn.seconds / longest).height(34.dp).clip(RoundedCornerShape(9.dp)).background(tone))
            Words(String.format(Locale.ROOT, "%s %.1f", turn.side, turn.seconds).replace('.', ','), Ink, 15.sp, Modifier.padding(horizontal = 9.dp))
        }
    }
}

/** Нога сбоку, как её видят датчики. */
@Composable
private fun Legs(figure: Figure) {
    val shank = figure.shank ?: return
    val thigh = figure.thigh ?: return
    val knee = 180 - (shank - thigh)
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Canvas(Modifier.weight(1f).height(230.dp)) {
            val bone = size.height * 0.34f
            val reach = up(up(Offset.Zero, shank, bone), thigh, bone).x // насколько таз ушёл вбок: рисуем посередине
            val ankle = Offset(size.width * 0.5f - reach * 0.7f, size.height * 0.94f)
            val kneeAt = up(ankle, shank, bone)
            val hip = up(kneeAt, thigh, bone)
            val tone = if (knee > 140) Sun else Grass
            drawLine(Mist, ankle - Offset(bone * 0.18f, 0f), ankle + Offset(bone * 0.42f, 0f), 9.dp.toPx(), StrokeCap.Round) // стопа
            stick(ankle, kneeAt, tone)
            stick(kneeAt, hip, tone)
            figure.back?.let { stick(hip, up(hip, it, bone * 0.95f), Snow) }
        }
        Column(Modifier.weight(0.7f)) {
            Words("колено", Mist, 17.sp)
            Words("${knee.toInt()}°", if (knee > 140) Sun else Grass, 40.sp, weight = FontWeight.Bold)
        }
    }
}

private fun up(from: Offset, lean: Float, length: Float): Offset {
    val angle = Math.toRadians(lean.toDouble())
    return from + Offset((sin(angle) * length).toFloat(), (-cos(angle) * length).toFloat())
}

private fun DrawScope.stick(from: Offset, to: Offset, tone: Color) {
    drawLine(tone, from, to, strokeWidth = 13.dp.toPx(), cap = StrokeCap.Round)
}

// ---------------------------------------------------------------------- кнопки

@Composable
private fun Buttons(now: State, hands: Hands) {
    if (now.check != null) {
        Big("Закрыть", Plate, Snow, Modifier.clickable(role = Role.Button, onClick = hands.checked))
        return
    }
    if (now.stage != Stage.Idle) {
        Stop(hands.stop)
        return
    }
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
        Words("Послушать пример", Sun, 17.sp, Modifier.clickable(role = Role.Button, onClick = hands.example).padding(vertical = 10.dp))
        if (now.worn.any { it.place != null }) {
            Words("Примерить датчики", Sun, 17.sp, Modifier.clickable(role = Role.Button, onClick = hands.fit).padding(vertical = 10.dp))
        }
    }
    Big("Поехали", Grass, Ink, Modifier.clickable(role = Role.Button, onClick = hands.go))
}

@Composable
private fun Big(words: String, tone: Color, ink: Color, act: Modifier) {
    Box(
        Modifier.fillMaxWidth().height(76.dp).clip(RoundedCornerShape(20.dp)).background(tone).then(act),
        contentAlignment = Alignment.Center,
    ) {
        Words(words, ink, 27.sp, weight = FontWeight.Bold)
    }
}

/** Остановить — удержать: в кармане экран и сам нажмётся. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Stop(stop: () -> Unit) {
    var tapped by remember { mutableStateOf(false) }
    Big(
        if (tapped) "Удержи, чтобы кончить" else "Стоп",
        Berry,
        Snow,
        Modifier.combinedClickable(role = Role.Button, onLongClick = stop) { tapped = true },
    )
}

@Composable
private fun Named(name: String, inside: @Composable () -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Words(name, Mist, 15.sp)
        inside()
    }
}

@Composable
private fun <T> Choice(all: List<T>, chosen: T, name: (T) -> String, choose: (T) -> Unit) {
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(Plate)) {
        all.chunked(if (all.size > 4) 3 else all.size).forEach { row ->
            Row(Modifier.fillMaxWidth()) {
                row.forEach { one ->
                    val on = one == chosen
                    Box(
                        Modifier.weight(1f).clip(RoundedCornerShape(14.dp)).background(if (on) Sun else Plate)
                            .clickable(role = Role.RadioButton) { choose(one) }.padding(vertical = 14.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        val weight = if (on) FontWeight.Bold else FontWeight.Normal
                        Words(name(one), if (on) Ink else Snow, 17.sp, weight = weight, align = TextAlign.Center)
                    }
                }
            }
        }
    }
}

@Composable
private fun Words(
    words: String,
    tone: Color,
    size: TextUnit,
    modifier: Modifier = Modifier,
    weight: FontWeight = FontWeight.Normal,
    align: TextAlign? = null,
) = Text(words, modifier, color = tone, fontSize = size, fontWeight = weight, textAlign = align, lineHeight = size * 1.25f)
