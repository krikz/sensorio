package io.github.krikz.sensorio

import android.annotation.SuppressLint
import android.content.Context
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.os.Bundle
import android.os.Handler
import kotlin.math.max

/** Сколько проехал, м, и как быстро, м/с, — самое большее. */
data class Trip(val metres: Float = 0f, val fastest: Float = 0f)

/**
 * Где едет человек: спутники раз в секунду. Для карты спуска — рельефа по одному движению не восстановить, за минуту ошибка пути
 * набегает метров на триста — и чтобы видеть, что он едет, когда снег мягкий и почти не трясёт. Только если он сам её включил.
 */
class Wayfinder(
    context: Context,
    private val work: Handler,
    private val passed: (atUs: Long, spot: Location, trip: Trip) -> Unit,
) : LocationListener {
    private val manager = context.getSystemService(LocationManager::class.java)
    private var last: Location? = null
    private var trip = Trip()

    /** Начать; нет спутников или не разрешили — `false`. */
    @SuppressLint("MissingPermission") // спрашивает MainActivity, а отозвали — поймаем
    fun listen(): Boolean {
        last = null
        trip = Trip()
        return try {
            manager.requestLocationUpdates(LocationManager.GPS_PROVIDER, STEP_MS, 0f, this, work.looper)
            true
        } catch (_: SecurityException) {
            false
        } catch (_: IllegalArgumentException) {
            false
        }
    }

    fun rest() = manager.removeUpdates(this)

    override fun onLocationChanged(spot: Location) {
        if (spot.hasAccuracy() && spot.accuracy > ROUGH_M) return
        // стоит на месте — точка всё равно гуляет на пару метров; ход считаем, когда ушёл дальше, чем она гуляет
        val step = last?.distanceTo(spot) ?: 0f
        if (last == null || step > STILL_M) last = spot
        trip = Trip(trip.metres + if (step > STILL_M) step else 0f, max(trip.fastest, if (spot.hasSpeed()) spot.speed else 0f))
        passed(spot.elapsedRealtimeNanos / 1000, spot, trip)
    }

    override fun onProviderEnabled(provider: String) = Unit

    override fun onProviderDisabled(provider: String) = Unit

    @Deprecated("до Андроида 11 его зовёт система")
    override fun onStatusChanged(provider: String?, status: Int, extras: Bundle?) = Unit

    private companion object {
        const val STEP_MS = 1000L
        const val ROUGH_M = 30f
        const val STILL_M = 4f
    }
}
