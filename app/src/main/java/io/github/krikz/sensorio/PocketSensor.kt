package io.github.krikz.sensorio

import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.os.Handler
import android.os.SystemClock
import kotlin.math.abs

/** Гироскоп и акселерометр самого телефона: в кармане он видит, как поворачивает тело. Есть барометр — и едет ли оно вниз. */
class PocketSensor(
    context: Context,
    private val work: Handler,
    private val moved: (atUs: Long, gyro: FloatArray, accel: FloatArray) -> Unit,
    private val pressed: (atUs: Long, hpa: Float) -> Unit,
) : SensorEventListener {
    private val manager = context.getSystemService(SensorManager::class.java)
    private val gyro = manager.getDefaultSensor(Sensor.TYPE_GYROSCOPE)
    private val accel = manager.getDefaultSensor(Sensor.TYPE_ACCELEROMETER)
    private val barometer = manager.getDefaultSensor(Sensor.TYPE_PRESSURE)
    private val pull = FloatArray(3)
    private var pulled = false
    private var shiftNs: Long? = null

    /** Когда гироскоп отозвался последний раз, мс от включения телефона; его не слушают — пусто. */
    var heardMs: Long? = null
        private set

    /** Начать; в телефоне нет гироскопа — `false`. */
    fun listen(): Boolean {
        if (gyro == null || accel == null) return false
        pulled = false
        shiftNs = null
        barometer?.let { manager.registerListener(this, it, BREATH_US, work) }
        manager.registerListener(this, accel, STEP_US, work)
        heardMs = SystemClock.elapsedRealtime()
        return manager.registerListener(this, gyro, STEP_US, work)
    }

    fun rest() {
        manager.unregisterListener(this)
        heardMs = null
    }

    override fun onSensorChanged(event: SensorEvent) {
        if (event.sensor.type == Sensor.TYPE_ACCELEROMETER) {
            event.values.copyInto(pull, endIndex = 3)
            pulled = true
            return
        }
        if (event.sensor.type == Sensor.TYPE_PRESSURE) {
            pressed(SystemClock.elapsedRealtimeNanos() / 1000, event.values[0]) // секунда туда-сюда высоте не важна
            return
        }
        heardMs = SystemClock.elapsedRealtime()
        if (!pulled) return
        // время отсчёта обычно от включения телефона, но на иных — от последнего сна
        val shift = shiftNs ?: (SystemClock.elapsedRealtimeNanos() - event.timestamp).let { gap ->
            (if (abs(gap) < 1_000_000_000L) 0L else gap).also { shiftNs = it }
        }
        moved((event.timestamp + shift) / 1000, event.values, pull)
    }

    override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) = Unit

    private companion object {
        const val STEP_US = 10_000
        const val BREATH_US = 200_000
    }
}
