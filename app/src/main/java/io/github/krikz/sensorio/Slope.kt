package io.github.krikz.sensorio

import java.util.Locale
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.sin

/** Место на спуске: когда, сколько метров на восток и на север от первого места дня, высота, м, и скорость, м/с. */
data class Spot(val atUs: Long, val east: Float, val north: Float, val high: Float, val speed: Float) {
    /** Сколько отсюда до другого места, м. */
    fun to(other: Spot) = hypot(other.east - east, other.north - north)
}

/** Путь за день, раз в секунду. Спуск из него вырезают по времени. */
class Track {
    private val spots = ArrayDeque<Spot>()
    private val jumps = mutableListOf<Long>()
    private var home: Pair<Double, Double>? = null

    /** Место со спутников; высоту, которой сам телефон не верит, не берём. */
    fun passed(atUs: Long, lat: Double, lon: Double, high: Float, closeM: Float, speed: Float) {
        if (high.isNaN() || closeM > CLOSE_M) return
        val (lat0, lon0) = home ?: (lat to lon).also { home = it }
        val north = Math.toRadians(lat - lat0) * EARTH_M
        val east = Math.toRadians(lon - lon0) * EARTH_M * cos(Math.toRadians(lat0))
        if (spots.size >= DAY) spots.removeFirst()
        spots.addLast(Spot(atUs, east.toFloat(), north.toFloat(), high, if (speed.isNaN()) 0f else speed))
    }

    /** Здесь он приземлился. */
    fun jumped(atUs: Long) {
        jumps += atUs
    }

    /** Кусок пути между этими временами; уместился на пятачке — смотреть не на что. */
    fun between(fromUs: Long, toUs: Long): Slope? {
        val piece = spots.filter { it.atUs in fromUs..toUs }
        return if (piece.size < 3) null else Slope(piece, jumps.filter { it in fromUs..toUs }).takeIf { it.metres > LEAST_M }
    }

    private companion object {
        const val EARTH_M = 6_371_000.0
        const val CLOSE_M = 20f
        const val LEAST_M = 30f

        /** Помним двенадцать часов. */
        const val DAY = 43_200
    }
}

/** Точка на картинке: вправо и вниз от середины, в радиусах пути; где под ней низ занавеса и насколько она далеко. */
data class Seen(val x: Float, val y: Float, val floor: Float, val deep: Float)

/** Спуск, каким его видели спутники. */
class Slope(whole: List<Spot>, landed: List<Long> = emptyList()) {
    val top = whole.maxOf { it.high }
    val low = whole.minOf { it.high }
    val drop = top - low
    val metres = whole.zipWithNext { one, next -> one.to(next) }.sum()
    val fastest = whole.maxOf { it.speed }

    /** Точки для рисунка: через равный путь — стоянки сжимаются сами — и не больше, чем видно на экране телефона. */
    val spots = mutableListOf(whole.first()).apply {
        whole.forEach { if (last().to(it) >= metres / DRAWN) add(it) }
        if (last() !== whole.last()) add(whole.last())
    }.toList()

    /** Какие из них — прыжки. */
    val jumps = landed.map { at -> spots.indices.minBy { abs(spots[it].atUs - at) } }

    private val east = (spots.minOf { it.east } + spots.maxOf { it.east }) / 2
    private val north = (spots.minOf { it.north } + spots.maxOf { it.north }) / 2
    private val radius = max(1f, spots.maxOf { hypot(it.east - east, it.north - north) })

    /** Высоту растягиваем: в настоящих долях и крутой склон выглядит полем. */
    private val stretch = (TALL * radius / max(drop, 1f)).coerceIn(1.4f, 4f) / radius

    /** Картинка во столько раз выше своей половины ширины, с какой стороны ни смотри. */
    val tall = 2 * sin(TILT) + drop * stretch * cos(TILT) + CURTAIN

    /** С этой стороны: [turn] — на сколько повернули, рад; ноль — стоим внизу, смотрим в гору, чуть сбоку. */
    fun seen(turn: Float): List<Seen> {
        val fall = atan2(spots.last().north - spots.first().north, spots.last().east - spots.first().east)
        val into = fall + PI.toFloat() + ASIDE + turn
        val (sin, cos) = sin(into) to cos(into)
        val middle = (drop * stretch * cos(TILT) - CURTAIN) / 2
        return spots.map {
            val (x, y) = (it.east - east) / radius to (it.north - north) / radius
            val deep = x * cos + y * sin
            val floor = middle - deep * sin(TILT)
            Seen(x * sin - y * cos, floor - (it.high - low) * stretch * cos(TILT), floor + CURTAIN, deep)
        }
    }

    /** «Путь 3,4 км, до 57 км/ч»; скорости телефон не знает — без неё. На сколько метров вниз — скажут слова итога. */
    fun told(): String {
        val speed = if (fastest < 1) "" else ", до ${(fastest * 3.6f).toInt()} км/ч"
        return "Путь ${way(metres)}$speed${if (jumps.isEmpty()) "" else "; флажок — прыжок"}"
    }

    private companion object {
        const val DRAWN = 240

        /** Смотрим сверху под таким углом и настолько сбоку, рад. */
        const val TILT = 0.52f
        const val ASIDE = 0.45f

        /** Перепад на картинке — хотя бы такая доля радиуса; ниже нижней точки занавес свисает вот настолько. */
        const val TALL = 0.4f
        const val CURTAIN = 0.08f
    }
}

/** «850 м», «3,4 км». */
fun way(metres: Float): String =
    if (metres < 1000) "${metres.toInt()} м" else String.format(Locale.ROOT, "%.1f км", metres / 1000).replace('.', ',')
