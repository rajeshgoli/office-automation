package com.rajesh.home.data

import android.annotation.SuppressLint
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCallback
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.bluetooth.le.ScanCallback
import android.bluetooth.le.ScanResult
import android.bluetooth.le.ScanSettings
import android.content.Context
import android.os.Build
import android.util.Log
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.Serializable
import java.util.UUID

/** What the nightlight is doing, in the app's units: percentages, not raw bytes. */
@Serializable
data class NightlightState(
    val on: Boolean = true,
    val red: Int = 255,
    val green: Int = 180,
    val blue: Int = 0,
    /** 0–100. */
    val brightness: Int = 45,
    /** A [HatchSound] id; 0 is no sound. */
    val sound: Int = 0,
    /** 0–100. */
    val volume: Int = 0,
) {
    val muted: Boolean get() = sound == 0 || volume == 0

    companion object {
        /** What Goodnight turns on unless this phone saved another: yellow, 45 %, no sound. */
        val GOODNIGHT = NightlightState()
    }
}

/** Sounds the original Hatch Rest plays, by its own track ids. */
enum class HatchSound(val id: Int, val label: String) {
    None(0, "No sound"),
    Stream(2, "Stream"),
    PinkNoise(3, "White noise"),
    Dryer(4, "Dryer"),
    Ocean(5, "Ocean"),
    Wind(6, "Wind"),
    Rain(7, "Rain"),
    Birds(9, "Birds"),
    Crickets(10, "Crickets"),
    Brahms(11, "Lullaby"),
    Twinkle(13, "Twinkle"),
    RockABye(14, "Rock-a-bye");

    companion object {
        fun of(id: Int): HatchSound = entries.firstOrNull { it.id == id } ?: None
    }
}

open class NightlightUnreachableException(message: String) : Exception(message)

/** A Bluetooth device seen while looking for the nightlight. */
data class NearbyDevice(val name: String?, val address: String, val rssi: Int)

/** Nothing looked like the nightlight; [nearby] lists what was seen, strongest first, to pick from. */
class NightlightNotFoundException(val nearby: List<NearbyDevice>) :
    NightlightUnreachableException("Couldn't tell which device is the nightlight")

/** The chosen device has no Hatch Rest controls. */
class NotANightlightException : NightlightUnreachableException("That device isn't a Hatch Rest")

/**
 * The original (Bluetooth-only) Hatch Rest, driven straight from this phone.
 * ASCII commands go to one GATT characteristic and the state comes back on
 * another. A connection stays open while the app uses it and closes after a
 * short idle, so the Hatch app can connect again.
 */
@SuppressLint("MissingPermission") // The caller asks for Bluetooth permission first.
class HatchRest(context: Context, private val scope: CoroutineScope) {
    private val appContext = context.applicationContext
    private val mutex = Mutex()
    private var gatt: BluetoothGatt? = null
    private var tx: BluetoothGattCharacteristic? = null
    private var feedback: BluetoothGattCharacteristic? = null
    private var ready: CompletableDeferred<Boolean>? = null
    private var pendingWrite: CompletableDeferred<Boolean>? = null
    private var pendingRead: CompletableDeferred<ByteArray?>? = null
    private var idleClose: Job? = null
    /** Services were listed on the last connect, so missing Hatch ones mean the wrong device. */
    @Volatile private var servicesFound = false

    private val adapter get() = appContext.getSystemService(BluetoothManager::class.java)?.adapter

    /** Reads the light. Returns the address it found, to remember for next time. */
    suspend fun read(knownAddress: String?): Pair<String, NightlightState> = mutex.withLock {
        val address = ensureConnected(knownAddress)
        address to readState()
    }

    /** Sets every part of the light to [state], then reads it back. */
    suspend fun apply(knownAddress: String?, state: NightlightState): Pair<String, NightlightState> = mutex.withLock {
        val address = ensureConnected(knownAddress)
        commandsFor(state).forEach { write(it) }
        delay(COMMAND_SETTLE_MS)
        address to readState()
    }

    fun close() {
        idleClose?.cancel()
        disconnect()
    }

    private suspend fun ensureConnected(knownAddress: String?): String {
        idleClose?.cancel()
        val current = gatt
        if (current != null && tx != null && feedback != null) {
            scheduleIdleClose()
            return current.device.address
        }
        disconnect()
        val bluetooth = adapter ?: throw NightlightUnreachableException("This phone has no Bluetooth")
        if (!bluetooth.isEnabled) throw NightlightUnreachableException("Bluetooth is off")
        val device = alreadyConnected(knownAddress) ?: scan(knownAddress)
        val connected = CompletableDeferred<Boolean>()
        ready = connected
        servicesFound = false
        gatt = device.connectGatt(appContext, false, callback, BluetoothDevice.TRANSPORT_LE)
        val ok = withTimeoutOrNull(CONNECT_TIMEOUT_MS) { connected.await() } ?: false
        if (!ok || tx == null || feedback == null) {
            val wrongDevice = servicesFound
            disconnect()
            if (wrongDevice) throw NotANightlightException()
            throw NightlightUnreachableException("Couldn't connect to the nightlight")
        }
        scheduleIdleClose()
        return device.address
    }

    /**
     * The nightlight while another app (the Hatch app) holds it: a connected
     * device stops advertising, but this app can share the connection.
     */
    private fun alreadyConnected(knownAddress: String?): BluetoothDevice? {
        val manager = appContext.getSystemService(BluetoothManager::class.java) ?: return null
        return runCatching { manager.getConnectedDevices(BluetoothProfile.GATT) }.getOrDefault(emptyList())
            .firstOrNull { device ->
                if (knownAddress != null) {
                    device.address.equals(knownAddress, ignoreCase = true)
                } else {
                    looksLikeHatch(runCatching { device.name }.getOrNull(), device.address, emptyList())
                }
            }
    }

    private suspend fun scan(knownAddress: String?): BluetoothDevice {
        val scanner = adapter?.bluetoothLeScanner ?: throw NightlightUnreachableException("Bluetooth is off")
        val found = CompletableDeferred<BluetoothDevice>()
        val seen = java.util.concurrent.ConcurrentHashMap<String, NearbyDevice>()
        val scanCallback = object : ScanCallback() {
            override fun onScanResult(callbackType: Int, result: ScanResult) {
                val address = result.device.address
                val name = result.scanRecord?.deviceName ?: runCatching { result.device.name }.getOrNull()
                seen[address] = NearbyDevice(name, address, result.rssi)
                val uuids = result.scanRecord?.serviceUuids.orEmpty().map { it.uuid }
                val matches = if (knownAddress != null) {
                    address.equals(knownAddress, ignoreCase = true)
                } else {
                    looksLikeHatch(name, address, uuids)
                }
                if (matches) found.complete(result.device)
            }
        }
        val settings = ScanSettings.Builder().setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY).build()
        scanner.startScan(null, settings, scanCallback)
        val device = try {
            withTimeoutOrNull(SCAN_TIMEOUT_MS) { found.await() }
        } finally {
            runCatching { scanner.stopScan(scanCallback) }
        }
        return device ?: throw NightlightNotFoundException(
            seen.values.sortedByDescending { it.rssi }.take(NEARBY_LIMIT),
        )
    }

    private suspend fun write(command: String) {
        val gatt = gatt ?: throw NightlightUnreachableException("The nightlight disconnected")
        val characteristic = tx ?: throw NightlightUnreachableException("The nightlight disconnected")
        val done = CompletableDeferred<Boolean>()
        pendingWrite = done
        val bytes = command.toByteArray(Charsets.US_ASCII)
        val started = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            gatt.writeCharacteristic(characteristic, bytes, BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT) ==
                BluetoothGatt.GATT_SUCCESS
        } else {
            @Suppress("DEPRECATION")
            characteristic.value = bytes
            characteristic.writeType = BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT
            @Suppress("DEPRECATION")
            gatt.writeCharacteristic(characteristic)
        }
        if (!started || withTimeoutOrNull(OPERATION_TIMEOUT_MS) { done.await() } != true) {
            disconnect()
            throw NightlightUnreachableException("The nightlight didn't take the change")
        }
    }

    private suspend fun readState(): NightlightState {
        val gatt = gatt ?: throw NightlightUnreachableException("The nightlight disconnected")
        val characteristic = feedback ?: throw NightlightUnreachableException("The nightlight disconnected")
        val done = CompletableDeferred<ByteArray?>()
        pendingRead = done
        if (!gatt.readCharacteristic(characteristic)) {
            throw NightlightUnreachableException("Couldn't read the nightlight")
        }
        val bytes = withTimeoutOrNull(OPERATION_TIMEOUT_MS) { done.await() }
            ?: throw NightlightUnreachableException("Couldn't read the nightlight")
        return parseFeedback(bytes) ?: throw NightlightUnreachableException("The nightlight sent something unexpected")
    }

    private fun scheduleIdleClose() {
        idleClose?.cancel()
        idleClose = scope.launch {
            delay(IDLE_CLOSE_MS)
            mutex.withLock { disconnect() }
        }
    }

    private fun disconnect() {
        gatt?.let {
            runCatching { it.disconnect() }
            runCatching { it.close() }
        }
        gatt = null
        tx = null
        feedback = null
        ready?.complete(false)
        pendingWrite?.complete(false)
        pendingRead?.complete(null)
    }

    private val callback = object : BluetoothGattCallback() {
        override fun onConnectionStateChange(gatt: BluetoothGatt, status: Int, newState: Int) {
            if (newState == BluetoothProfile.STATE_CONNECTED && status == BluetoothGatt.GATT_SUCCESS) {
                gatt.discoverServices()
            } else if (newState == BluetoothProfile.STATE_DISCONNECTED || status != BluetoothGatt.GATT_SUCCESS) {
                Log.i(TAG, "Nightlight disconnected (status $status)")
                if (this@HatchRest.gatt === gatt) {
                    this@HatchRest.gatt = null
                    tx = null
                    feedback = null
                }
                runCatching { gatt.close() }
                ready?.complete(false)
                pendingWrite?.complete(false)
                pendingRead?.complete(null)
            }
        }

        override fun onServicesDiscovered(gatt: BluetoothGatt, status: Int) {
            servicesFound = status == BluetoothGatt.GATT_SUCCESS
            tx = gatt.getService(REST_SERVICE)?.getCharacteristic(TX_CHARACTERISTIC)
            feedback = gatt.getService(ADVERTISING_SERVICE)?.getCharacteristic(FEEDBACK_CHARACTERISTIC)
            ready?.complete(status == BluetoothGatt.GATT_SUCCESS && tx != null && feedback != null)
        }

        override fun onCharacteristicWrite(gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic, status: Int) {
            pendingWrite?.complete(status == BluetoothGatt.GATT_SUCCESS)
        }

        override fun onCharacteristicRead(
            gatt: BluetoothGatt,
            characteristic: BluetoothGattCharacteristic,
            value: ByteArray,
            status: Int,
        ) {
            pendingRead?.complete(if (status == BluetoothGatt.GATT_SUCCESS) value else null)
        }

        @Deprecated("Called instead of the ByteArray overload before Android 13")
        override fun onCharacteristicRead(gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic, status: Int) {
            @Suppress("DEPRECATION")
            pendingRead?.complete(if (status == BluetoothGatt.GATT_SUCCESS) characteristic.value else null)
        }
    }

    companion object {
        private const val TAG = "HatchRest"
        val ADVERTISING_SERVICE: UUID = UUID.fromString("02260001-5efd-47eb-9c1a-de53f7a2b232")
        val FEEDBACK_CHARACTERISTIC: UUID = UUID.fromString("02260002-5efd-47eb-9c1a-de53f7a2b232")
        val REST_SERVICE: UUID = UUID.fromString("02240001-5efd-47eb-9c1a-de53f7a2b232")
        val TX_CHARACTERISTIC: UUID = UUID.fromString("02240002-5efd-47eb-9c1a-de53f7a2b232")
        private const val HATCH_ADDRESS_PREFIX = "F3:53:11"
        private const val SCAN_TIMEOUT_MS = 8_000L
        private const val NEARBY_LIMIT = 12
        private const val CONNECT_TIMEOUT_MS = 15_000L
        private const val OPERATION_TIMEOUT_MS = 5_000L
        private const val COMMAND_SETTLE_MS = 250L
        private const val IDLE_CLOSE_MS = 30_000L

        /** A Hatch by its name, its advertised services, or its maker's address block. */
        fun looksLikeHatch(name: String?, address: String, serviceUuids: List<UUID>): Boolean {
            val lower = name?.lowercase().orEmpty()
            return "hatch" in lower ||
                lower.startsWith("rest") ||
                ADVERTISING_SERVICE in serviceUuids ||
                REST_SERVICE in serviceUuids ||
                address.uppercase().startsWith(HATCH_ADDRESS_PREFIX)
        }

        private fun hex(value: Int): String = "%02X".format(value.coerceIn(0, 255))

        private fun toByte(percent: Int): Int = (percent.coerceIn(0, 100) * 255) / 100

        private fun toPercent(byte: Int): Int = Math.round(byte * 100 / 255f)

        /** Power, colour and brightness, then sound and volume, as the Rest's ASCII commands. */
        fun commandsFor(state: NightlightState): List<String> {
            val sound = if (state.on) state.sound else 0
            return listOf(
                "SI" + if (state.on) "01" else "00",
                "SC" + hex(state.red) + hex(state.green) + hex(state.blue) + hex(toByte(state.brightness)),
                "SN" + hex(sound),
                "SV" + hex(toByte(state.volume)),
            )
        }

        /** The feedback characteristic: tagged fields, T (time, 4 bytes), C (r, g, b, brightness), S (sound, volume), P (power). */
        fun parseFeedback(bytes: ByteArray): NightlightState? {
            fun at(index: Int): Int = bytes[index].toInt() and 0xFF
            var color: IntArray? = null
            var sound = 0
            var volume = 0
            var power: Boolean? = null
            var index = 0
            while (index < bytes.size) {
                val length = when (at(index)) {
                    0x54 -> 4
                    0x43 -> 4
                    0x53 -> 2
                    0x50 -> 1
                    else -> break
                }
                if (index + length >= bytes.size) break
                when (at(index)) {
                    0x43 -> color = intArrayOf(at(index + 1), at(index + 2), at(index + 3), at(index + 4))
                    0x53 -> {
                        sound = at(index + 1)
                        volume = at(index + 2)
                    }
                    0x50 -> power = at(index + 1).let { it != 0 && it and 0xC0 == 0 }
                }
                index += length + 1
            }
            val rgba = color ?: return null
            return NightlightState(
                on = power ?: true,
                red = rgba[0],
                green = rgba[1],
                blue = rgba[2],
                brightness = toPercent(rgba[3]),
                sound = sound,
                volume = toPercent(volume),
            )
        }
    }
}
