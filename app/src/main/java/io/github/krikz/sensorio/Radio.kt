package io.github.krikz.sensorio

import android.annotation.SuppressLint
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
import android.content.Context
import android.os.Build
import android.os.Handler
import android.os.ParcelUuid
import android.os.SystemClock
import java.util.UUID

/** Датчики по Bluetooth LE: найти, подключиться, слушать. Разрешение спрашивает экран — до первого вызова. */
@SuppressLint("MissingPermission")
class Radio(
    private val context: Context,
    private val work: Handler,
    private val found: (address: String, name: String, battery: Int?, trouble: String?) -> Unit,
    private val changed: (address: String, alive: Boolean) -> Unit,
    private val heard: (address: String, bytes: ByteArray, atUs: Long) -> Unit,
) {
    private val adapter get() = context.getSystemService(BluetoothManager::class.java)?.adapter
    private val links = mutableMapOf<String, BluetoothGatt>()
    private var searching = false

    private val scan = object : ScanCallback() {
        override fun onScanResult(type: Int, result: ScanResult) {
            val name = result.scanRecord?.deviceName ?: result.device.address.takeLast(5)
            // заряд и беды датчик пишет прямо в объявлении: подключаться ради них не нужно
            val told = result.scanRecord?.getManufacturerSpecificData(MAKER)?.takeIf { it.size >= 2 }
            val state = told?.get(1)?.toInt() ?: 0
            val trouble = if (state and NO_SENSOR != 0) "датчик движения не отвечает" else null
            work.post { found(result.device.address, name, told?.get(0)?.toInt()?.takeIf { it in 1..100 }, trouble) }
        }
    }

    /** Искать; Bluetooth выключен или его нет — `false`. */
    fun search(on: Boolean): Boolean {
        val scanner = adapter?.takeIf { it.isEnabled }?.bluetoothLeScanner ?: return false
        if (on == searching) return true
        searching = on
        if (on) {
            val ours = ScanFilter.Builder().setServiceUuid(ParcelUuid(SERVICE)).build()
            val quick = ScanSettings.Builder().setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY).build()
            scanner.startScan(listOf(ours), quick, scan)
        } else {
            scanner.stopScan(scan)
        }
        return true
    }

    /** Слушать этот датчик, а пропадёт — ждать, пока вернётся. */
    fun link(address: String) {
        if (address in links) return
        val device = adapter?.takeIf { it.isEnabled }?.getRemoteDevice(address) ?: return
        links[address] = device.connectGatt(context, true, Link(address), BluetoothDevice.TRANSPORT_LE)
    }

    fun drop(address: String) {
        links.remove(address)?.run {
            disconnect()
            close()
        }
    }

    fun dropAll() = links.keys.toList().forEach(::drop)

    /** Соединение с одним датчиком. Просьбы — по одной, следующая после ответа: иначе Андроид их теряет. */
    private inner class Link(private val address: String) : BluetoothGattCallback() {
        override fun onConnectionStateChange(gatt: BluetoothGatt, status: Int, state: Int) {
            if (state == BluetoothProfile.STATE_CONNECTED) {
                gatt.requestMtu(MTU)
            } else {
                work.post { changed(address, false) }
            }
        }

        override fun onMtuChanged(gatt: BluetoothGatt, mtu: Int, status: Int) {
            gatt.discoverServices()
        }

        override fun onServicesDiscovered(gatt: BluetoothGatt, status: Int) {
            val pose = gatt.getService(SERVICE)?.getCharacteristic(POSE) ?: return
            gatt.setCharacteristicNotification(pose, true)
            val switch = pose.getDescriptor(SWITCH) ?: return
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
            if (status == BluetoothGatt.GATT_SUCCESS) work.post { changed(address, true) }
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

        private fun take(value: ByteArray) {
            val atUs = SystemClock.elapsedRealtimeNanos() / 1000
            val bytes = value.copyOf()
            work.post { heard(address, bytes, atUs) }
        }
    }

    private companion object {
        // те же, что в core/motion/src/packet.rs
        val SERVICE: UUID = UUID.fromString("5e4501a0-7c1e-4b5a-9a3d-0c6b7f5e2d10")
        val POSE: UUID = UUID.fromString("5e4501a1-7c1e-4b5a-9a3d-0c6b7f5e2d10")
        val SWITCH: UUID = UUID.fromString("00002902-0000-1000-8000-00805f9b34fb")
        const val MTU = 247

        // данные производителя, firmware/src/link.c: заряд, % и состояние
        const val MAKER = 0xFFFF
        const val NO_SENSOR = 128
    }
}
