package io.github.krikz.sensorio

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat

/** Держит приложение живым в кармане: экран погашен, а датчики слушаем. Сама работа — в [Trainer]. */
class PocketService : Service() {
    private var awake: PowerManager.WakeLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == STOP) {
            trainer().stop()
            return START_NOT_STICKY
        }
        ServiceCompat.startForeground(this, 1, notice(), kind())
        if (awake == null) {
            awake = getSystemService(PowerManager::class.java)
                .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "sensorio:pocket")
                .apply { acquire(LONGEST_MS) }
        }
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        awake?.takeIf { it.isHeld }?.release()
        super.onDestroy()
    }

    private fun kind(): Int {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return 0
        // без этого вида спутников с погашенным экраном не видно
        val way = if (trainer().state.value.mapped && given(Manifest.permission.ACCESS_FINE_LOCATION)) {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_LOCATION
        } else {
            0
        }
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE) return way
        val radio = if (given(Manifest.permission.BLUETOOTH_CONNECT)) ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE else 0
        return ServiceInfo.FOREGROUND_SERVICE_TYPE_HEALTH or radio or way
    }

    private fun given(right: String) = checkSelfPermission(right) == PackageManager.PERMISSION_GRANTED

    private fun notice(): Notification {
        val channel = NotificationChannel(CHANNEL, getString(R.string.channel), NotificationManager.IMPORTANCE_LOW)
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
        val still = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), still)
        val stop = PendingIntent.getService(this, 1, Intent(this, PocketService::class.java).setAction(STOP), still)
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.pocket)
            .setContentTitle(getString(R.string.listening))
            .setContentText(getString(R.string.listening_more))
            .setContentIntent(open)
            .setOngoing(true)
            .addAction(Notification.Action.Builder(null, getString(R.string.stop), stop).build())
            .build()
    }

    companion object {
        private const val CHANNEL = "going"
        private const val STOP = "stop"
        private const val LONGEST_MS = 10 * 60 * 60 * 1000L

        fun start(context: Context) = ContextCompat.startForegroundService(context, Intent(context, PocketService::class.java))

        fun stop(context: Context) = context.stopService(Intent(context, PocketService::class.java))
    }
}
