package io.github.krikz.sensorio

import kotlin.math.abs
import kotlin.math.hypot

/** Точка на снимке: доли ширины и высоты, от левого верхнего угла. */
data class Pt(val x: Float, val y: Float)

/**
 * Своя доска на снимке сверху, со стороны креплений: где нос, хвост и крепления и какой она длины. Отсюда — масштаб и центр
 * стойки, и след того, куда человек давит (`Core.balance`, ядро `balance.rs`), ложится на его же доску в её размер.
 *
 * Снимок сверху: у стоящего левой ногой вперёд при носе вверху пятки — слева, у гуфи — справа.
 */
data class BoardPhoto(
    val file: String,
    val nose: Pt? = null,
    val tail: Pt? = null,
    val front: Pt? = null,
    val back: Pt? = null,
    val lengthCm: Float? = null,
) {
    /** Что ткнуть следующим; всё отмечено — пусто. */
    val ask: String?
        get() = when {
            nose == null -> "Ткни в нос доски"
            tail == null -> "Теперь — в хвост"
            front == null -> "Переднее крепление, середину"
            back == null -> "Заднее крепление"
            else -> null
        }

    val ready: Boolean
        get() = ask == null && (lengthCm ?: 0f) in LENGTHS

    /** Отметить следующее место. */
    fun tapped(at: Pt): BoardPhoto = when {
        nose == null -> copy(nose = at)
        tail == null -> copy(tail = at)
        front == null -> copy(front = at)
        back == null -> copy(back = at)
        else -> this
    }

    /** Ширина стойки, см: между креплениями. */
    fun stanceCm(width: Float, height: Float): Float? {
        val (nose, tail, front, back, length) = listOf(nose, tail, front, back, lengthCm)
        if (nose !is Pt || tail !is Pt || front !is Pt || back !is Pt || length !is Float) return null
        val scale = hypot((nose.x - tail.x) * width, (nose.y - tail.y) * height) / length
        return hypot((front.x - back.x) * width, (front.y - back.y) * height) / scale
    }

    /**
     * Куда на снимке размером `width`×`height` точек ложится `across` см к пяткам и `along` см к носу от центра стойки.
     * Доска не отмечена — `null`.
     */
    fun place(across: Float, along: Float, leftFront: Boolean, width: Float, height: Float): Pair<Float, Float>? {
        val nose = nose ?: return null
        val tail = tail ?: return null
        val front = front ?: return null
        val back = back ?: return null
        val length = lengthCm ?: return null
        val (dx, dy) = (nose.x - tail.x) * width to (nose.y - tail.y) * height
        val pixels = hypot(dx, dy)
        if (pixels < 1f || length <= 0f) return null
        val (ux, uy) = dx / pixels to dy / pixels
        // на экране Y смотрит вниз: слева от носа — это (uy, -ux)
        val (hx, hy) = if (leftFront) uy to -ux else -uy to ux
        val perCm = pixels / length
        val cx = (front.x + back.x) / 2 * width
        val cy = (front.y + back.y) / 2 * height
        return (cx + (ux * along + hx * across) * perCm) to (cy + (uy * along + hy * across) * perCm)
    }

    /** Одной строкой — в настройки. */
    fun saved(): String = listOf(file, nose, tail, front, back, lengthCm)
        .joinToString(";") { part -> if (part is Pt) "${part.x},${part.y}" else part?.toString() ?: "" }

    companion object {
        /** Какой длины бывают доски, см: иначе — опечатка. */
        val LENGTHS = 80f..200f

        fun read(text: String?): BoardPhoto? {
            val parts = text?.split(";") ?: return null
            if (parts.size != 6 || parts[0].isEmpty()) return null
            fun pt(part: String) = part.split(",").mapNotNull { it.toFloatOrNull() }.takeIf { it.size == 2 }?.let { Pt(it[0], it[1]) }
            return BoardPhoto(parts[0], pt(parts[1]), pt(parts[2]), pt(parts[3]), pt(parts[4]), parts[5].toFloatOrNull())
        }
    }
}

/** Куда давил, см от центра стойки: к пяткам и к носу. Дальше края доски не бывает — это остановки и падения. */
data class Press(val across: Float, val along: Float) {
    val sane: Boolean
        get() = abs(across) < 30f && abs(along) < 80f
}
