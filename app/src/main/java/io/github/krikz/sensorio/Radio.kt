package io.github.krikz.sensorio

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCallback
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothGattDescriptor
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.bluetooth.le.ScanCallback
import android.bluetooth.le.ScanFilter
import android.bluetooth.le.ScanResult
import android.bluetooth.le.ScanSettings
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.os.Build
import android.os.Handler
import android.os.ParcelUuid
import android.os.SystemClock
import java.util.UUID

/**
 * Датчики по Bluetooth LE. Разрешение спрашивает экран — до первого вызова; звать из нити [work], туда же приходят и ответы.
 *
 * Подключаемся только к тому, кого слышим сейчас: по одному адресу после перезагрузки телефона нельзя — у датчика он
 * «случайного» вида, а это Андроид помнит лишь с поиска. Потеряли — снова ищем: с отбором по службе поиск идёт и с
 * погашенным экраном.
 */
@SuppressLint("MissingPermission")
class Radio(
    private val context: Context,
    private val work: Handler,
    private val found: (address: String, name: String, battery: Int?, plugged: Boolean, trouble: String?) -> Unit,
    private val silent: (address: String) -> Unit,
    private val heard: (address: String, bytes: ByteArray, atUs: Long) -> Unit,
) {
    private val adapter get() = context.getSystemService(BluetoothManager::class.java)?.adapter
    private val links = mutableMapOf<String, BluetoothGatt>()
    private val wanted = mutableSetOf<String>()

    /** Кого подключаем: прямые подключения Андроид ведёт по одному. */
    private var joining: String? = null

    /** Чью прошивку меняем и кому сказать, вышло ли. */
    private var updating: Pair<String, (Boolean) -> Unit>? = null
    private var searching = false
    private var listening = false

    init {
        val switched = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                val state = intent.getIntExtra(BluetoothAdapter.EXTRA_STATE, BluetoothAdapter.ERROR)
                if (state == BluetoothAdapter.STATE_ON || state == BluetoothAdapter.STATE_OFF) work.post(::restarted)
            }
        }
        context.registerReceiver(switched, IntentFilter(BluetoothAdapter.ACTION_STATE_CHANGED))
    }

    /** Искать новых — для списка на экране; Bluetooth выключен или его нет — `false`. */
    fun search(on: Boolean): Boolean {
        searching = on
        return listen() || !on
    }

    /** Слушать этих, а пропадёт кто — ждать, пока вернётся; Bluetooth выключен — `false`, включат — начнём. */
    fun want(addresses: Collection<String>): Boolean {
        wanted += addresses
        return listen()
    }

    /** Позвать загрузчик датчика: плата станет на компьютере диском для новой прошивки. Не в USB — датчик откажет. */
    fun update(address: String, done: (well: Boolean) -> Unit) {
        val mine = address to done
        updating = mine
        work.postDelayed({ if (updating === mine) updated(address, false) }, UPDATE_MS)
        listen()
    }

    private fun updated(address: String, well: Boolean) {
        val (waited, done) = updating ?: return
        if (waited != address) return
        updating = null
        leave(address)
        done(well)
        listen()
    }

    fun dropAll() {
        wanted.clear()
        links.keys.toList().forEach(::leave)
        listen()
    }

    private fun leave(address: String) {
        links.remove(address)?.run {
            disconnect()
            close()
        }
        if (joining == address) joining = null
    }

    /** Bluetooth выключили или включили: прежние соединения мертвы, поиск остановлен. */
    private fun restarted() {
        links.keys.toList().forEach { address ->
            leave(address)
            silent(address)
        }
        listening = false
        listen()
    }

    /** Эфир нужен, пока ищем новых или не хватает своих. Лишний раз не дёргаем: пять запусков за полминуты — и молчит. */
    private fun listen(): Boolean {
        val needed = searching || updating != null || wanted.any { it !in links }
        val scanner = adapter?.takeIf { allowed() && it.isEnabled }?.bluetoothLeScanner
        if (scanner == null) {
            listening = false
            return !needed
        }
        if (needed && !listening) {
            val ours = ScanFilter.Builder().setServiceUuid(ParcelUuid(SERVICE)).build()
            val quick = ScanSettings.Builder().setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY).build()
            scanner.startScan(listOf(ours), quick, scan)
            listening = true
        } else if (!needed && listening) {
            scanner.stopScan(scan)
            listening = false
        }
        return true
    }

    private fun allowed() = Build.VERSION.SDK_INT < Build.VERSION_CODES.S ||
        context.checkSelfPermission(Manifest.permission.BLUETOOTH_SCAN) == PackageManager.PERMISSION_GRANTED

    private val scan = object : ScanCallback() {
        override fun onScanResult(type: Int, result: ScanResult) {
            work.post { seen(result) }
        }

        override fun onScanFailed(code: Int) {
            work.post { listening = false }
            work.postDelayed(::listen, AGAIN_MS)
        }
    }

    private fun seen(result: ScanResult) {
        val address = result.device.address
        val name = result.scanRecord?.deviceName ?: address.takeLast(5)
        // заряд и беды датчик пишет прямо в объявлении: подключаться ради них не нужно
        val told = result.scanRecord?.getManufacturerSpecificData(MAKER)?.takeIf { it.size >= 2 }
        val state = told?.get(1)?.toInt() ?: 0
        val trouble = if (state and NO_SENSOR != 0) "датчик движения не отвечает" else null
        found(address, name, told?.get(0)?.toInt()?.takeIf { it in 1..100 }, state and PLUGGED != 0, trouble)
        if (address in links || joining != null) return
        when (address) {
            updating?.first -> join(result.device, Update(address))
            in wanted -> join(result.device, Link(address))
        }
    }

    private fun join(device: BluetoothDevice, talk: BluetoothGattCallback) {
        joining = device.address
        links[device.address] =
            device.connectGatt(context, false, talk, BluetoothDevice.TRANSPORT_LE, BluetoothDevice.PHY_LE_1M_MASK, work)
    }

    /** Соединение ради одной записи: «стань диском». */
    private inner class Update(private val address: String) : BluetoothGattCallback() {
        override fun onConnectionStateChange(gatt: BluetoothGatt, status: Int, state: Int) {
            val joined = state == BluetoothProfile.STATE_CONNECTED && status == BluetoothGatt.GATT_SUCCESS
            if (!joined || !gatt.discoverServices()) updated(address, false)
        }

        override fun onServicesDiscovered(gatt: BluetoothGatt, status: Int) {
            val door = gatt.getService(SERVICE)?.getCharacteristic(DOOR)
            if (door == null) {
                updated(address, false) // прошивка старше этой двери
            } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                gatt.writeCharacteristic(door, WORD, BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT)
            } else {
                @Suppress("DEPRECATION")
                door.value = WORD
                @Suppress("DEPRECATION")
                gatt.writeCharacteristic(door)
            }
        }

        override fun onCharacteristicWrite(gatt: BluetoothGatt, to: BluetoothGattCharacteristic, status: Int) =
            updated(address, status == BluetoothGatt.GATT_SUCCESS)
    }

    /** Соединение с одним датчиком. Просьбы — по одной, следующая после ответа: иначе Андроид их теряет. */
    private inner class Link(private val address: String) : BluetoothGattCallback() {
        override fun onConnectionStateChange(gatt: BluetoothGatt, status: Int, state: Int) {
            if (state == BluetoothProfile.STATE_CONNECTED && status == BluetoothGatt.GATT_SUCCESS) {
                gatt.requestMtu(MTU)
            } else {
                lost()
            }
        }

        override fun onMtuChanged(gatt: BluetoothGatt, mtu: Int, status: Int) {
            if (!gatt.discoverServices()) lost()
        }

        override fun onServicesDiscovered(gatt: BluetoothGatt, status: Int) {
            val pose = gatt.getService(SERVICE)?.getCharacteristic(POSE)
            val switch = pose?.getDescriptor(SWITCH)
            if (pose == null || switch == null) {
                lost()
                return
            }
            gatt.setCharacteristicNotification(pose, true)
            val on = BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                gatt.writeDescriptor(switch, on)
            } else {
                @Suppress("DEPRECATION")
                switch.value = on
                @Suppress("DEPRECATION")
                gatt.writeDescriptor(switch)
            }
        }

        override fun onDescriptorWrite(gatt: BluetoothGatt, descriptor: BluetoothGattDescriptor, status: Int) {
            if (status != BluetoothGatt.GATT_SUCCESS) {
                lost()
                return
            }
            if (joining == address) joining = null
            listen()
        }

        /** Не вышло или ушёл: забыть соединение и ждать, пока датчик объявится снова. */
        private fun lost() {
            leave(address)
            silent(address)
            listen()
        }

        override fun onCharacteristicChanged(gatt: BluetoothGatt, from: BluetoothGattCharacteristic, value: ByteArray) =
            take(value)

        @Deprecated("До Андроида 13")
        override fun onCharacteristicChanged(gatt: BluetoothGatt, from: BluetoothGattCharacteristic) {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
                @Suppress("DEPRECATION")
                take(from.value)
            }
        }

        private fun take(value: ByteArray) = heard(address, value.copyOf(), SystemClock.elapsedRealtimeNanos() / 1000)
    }

    private companion object {
        // те же, что в core/motion/src/packet.rs
        val SERVICE: UUID = UUID.fromString("5e4501a0-7c1e-4b5a-9a3d-0c6b7f5e2d10")
        val POSE: UUID = UUID.fromString("5e4501a1-7c1e-4b5a-9a3d-0c6b7f5e2d10")
        val SWITCH: UUID = UUID.fromString("00002902-0000-1000-8000-00805f9b34fb")
        const val MTU = 247
        const val AGAIN_MS = 30_000L

        // firmware/src/link.c: слово целиком, чтобы не позвать загрузчик случайно
        val DOOR: UUID = UUID.fromString("5e4501a4-7c1e-4b5a-9a3d-0c6b7f5e2d10")
        val WORD = "UF2".toByteArray()
        const val UPDATE_MS = 15_000L

        // данные производителя, firmware/src/link.c: заряд, % и состояние
        const val MAKER = 0xFFFF
        const val PLUGGED = 1
        const val NO_SENSOR = 128
    }
}
