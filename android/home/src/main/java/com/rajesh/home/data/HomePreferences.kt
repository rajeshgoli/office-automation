package com.rajesh.home.data

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.longPreferencesKey
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.core.stringSetPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.map
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.MapSerializer
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.json.Json

enum class TempUnit(val wire: String, val label: String) {
    F("f", "°F"),
    C("c", "°C");

    companion object {
        fun fromWire(value: String?): TempUnit = entries.firstOrNull { it.wire == value } ?: F
    }
}

/** What tapping a room's icon turns it on to. */
@Serializable
data class QuickOn(
    val mode: String = RoomMode.Auto.wire,
    @SerialName("target_temp_f") val targetTempF: Int = 70,
) {
    /** Always on: the house decides between heat and cool. */
    val roomMode: RoomMode get() = RoomMode.Auto
}

/** Kinds of notification a phone can turn off, each covering some alert kinds. */
enum class NotifyCategory(val wire: String, val label: String, val detail: String, val kinds: Set<String>) {
    Door("door", "Front door at night", "Left unlocked for a while after 10 PM", setOf("door_unlocked")),
    Air("air", "Air quality", "A room's air is very stale or dusty", setOf("very_stale", "dusty")),
    Monitors("monitors", "Air monitors", "A monitor needs charging or stops reporting", setOf("battery_low", "monitor_offline")),
    Pollen("pollen", "Pollen", "A high pollen day", setOf("pollen_high"));

    companion object {
        fun forKind(kind: String): NotifyCategory? = entries.firstOrNull { kind in it.kinds }
    }
}

private val Context.homePrefs: DataStore<Preferences> by preferencesDataStore(name = "home_prefs")

/**
 * Choices that belong to whoever holds this phone, not to the house: the
 * temperature unit, names for rooms and one-tap settings. Never sent to the
 * server.
 */
class HomePreferences(private val context: Context) {
    private object Keys {
        val UNIT = stringPreferencesKey("temp_unit")
        val ROOM_NAMES = stringPreferencesKey("room_names")
        val QUICK_ON = stringPreferencesKey("quick_on")
        val NOTIFY_OFF = stringSetPreferencesKey("notify_off")
        val NOTIFIED_ALERTS = stringSetPreferencesKey("notified_alerts")
        val HEARTS_SEEN = longPreferencesKey("hearts_seen")
        val HEARTS_NOTIFIED = longPreferencesKey("hearts_notified")
        val HEARTS_SENT = stringSetPreferencesKey("hearts_sent")
        val NIGHTLIGHT_ADDRESS = stringPreferencesKey("nightlight_address")
        val NIGHTLIGHT_GOODNIGHT = stringPreferencesKey("nightlight_goodnight")
    }

    private val json = Json { ignoreUnknownKeys = true }
    private val namesSerializer = MapSerializer(String.serializer(), String.serializer())
    private val quickOnSerializer = MapSerializer(String.serializer(), QuickOn.serializer())

    val unit: Flow<TempUnit> = context.homePrefs.data.map { TempUnit.fromWire(it[Keys.UNIT]) }

    /** Keyed by zone serial. */
    val roomNames: Flow<Map<String, String>> = context.homePrefs.data.map { prefs ->
        decode(prefs[Keys.ROOM_NAMES]) { json.decodeFromString(namesSerializer, it) }
    }

    /** Keyed by zone serial. */
    val quickOn: Flow<Map<String, QuickOn>> = context.homePrefs.data.map { prefs ->
        decode(prefs[Keys.QUICK_ON]) { json.decodeFromString(quickOnSerializer, it) }
    }

    /** Notification categories this phone has turned off. */
    val notifyOff: Flow<Set<NotifyCategory>> = context.homePrefs.data.map { prefs ->
        prefs[Keys.NOTIFY_OFF].orEmpty().mapNotNull { wire -> NotifyCategory.entries.firstOrNull { it.wire == wire } }.toSet()
    }

    suspend fun setNotify(category: NotifyCategory, on: Boolean) {
        context.homePrefs.edit { prefs ->
            val off = prefs[Keys.NOTIFY_OFF].orEmpty()
            prefs[Keys.NOTIFY_OFF] = if (on) off - category.wire else off + category.wire
        }
    }

    /**
     * Alert ids from [active] not notified yet. Records them, and forgets ids
     * no longer active so the set stays small.
     */
    suspend fun takeNewAlerts(active: List<HouseAlert>): List<HouseAlert> {
        var fresh = emptyList<HouseAlert>()
        context.homePrefs.edit { prefs ->
            val notified = prefs[Keys.NOTIFIED_ALERTS].orEmpty()
            fresh = active.filter { it.id !in notified }
            prefs[Keys.NOTIFIED_ALERTS] = active.map { it.id }.toSet()
        }
        return fresh
    }

    /**
     * Whether [hearts] should rain on this phone now: newer than any it has
     * shown, not sent from here, and sent within the last day. Marks them
     * shown.
     */
    suspend fun takeHeartsToShow(hearts: HouseHearts?, nowSeconds: Double): Boolean {
        hearts ?: return false
        var show = false
        context.homePrefs.edit { prefs ->
            val seen = prefs[Keys.HEARTS_SEEN] ?: 0L
            if (hearts.id > seen) {
                prefs[Keys.HEARTS_SEEN] = hearts.id
                show = hearts.id.toString() !in prefs[Keys.HEARTS_SENT].orEmpty() &&
                    nowSeconds - hearts.sentAt < HEARTS_FRESH_SECONDS
            }
        }
        return show
    }

    /** Like [takeHeartsToShow] for the notification, without marking them shown. */
    suspend fun takeHeartsToNotify(hearts: HouseHearts?, nowSeconds: Double): Boolean {
        hearts ?: return false
        var notify = false
        context.homePrefs.edit { prefs ->
            val handled = maxOf(prefs[Keys.HEARTS_SEEN] ?: 0L, prefs[Keys.HEARTS_NOTIFIED] ?: 0L)
            if (hearts.id > handled) {
                prefs[Keys.HEARTS_NOTIFIED] = hearts.id
                notify = hearts.id.toString() !in prefs[Keys.HEARTS_SENT].orEmpty() &&
                    nowSeconds - hearts.sentAt < HEARTS_FRESH_SECONDS
            }
        }
        return notify
    }

    /** Hearts this phone sent, so they don't rain back on it. */
    suspend fun recordHeartsSent(hearts: HouseHearts) {
        context.homePrefs.edit { prefs ->
            val sent = (prefs[Keys.HEARTS_SENT].orEmpty() + hearts.id.toString())
                .sortedByDescending { it.toLongOrNull() ?: 0L }
                .take(20)
                .toSet()
            prefs[Keys.HEARTS_SENT] = sent
            prefs[Keys.HEARTS_SEEN] = maxOf(prefs[Keys.HEARTS_SEEN] ?: 0L, hearts.id)
        }
    }

    suspend fun setUnit(unit: TempUnit) {
        context.homePrefs.edit { it[Keys.UNIT] = unit.wire }
    }

    /** A blank name goes back to the name the heat pump has. */
    suspend fun setRoomName(serial: String, name: String) {
        context.homePrefs.edit { prefs ->
            val names = decode(prefs[Keys.ROOM_NAMES]) { json.decodeFromString(namesSerializer, it) }
            val trimmed = name.trim().take(MAX_NAME_LENGTH)
            val next = if (trimmed.isEmpty()) names - serial else names + (serial to trimmed)
            prefs[Keys.ROOM_NAMES] = json.encodeToString(namesSerializer, next)
        }
    }

    /** The Bluetooth address of the nightlight this phone found, once it has. */
    val nightlightAddress: Flow<String?> = context.homePrefs.data.map { it[Keys.NIGHTLIGHT_ADDRESS] }

    suspend fun setNightlightAddress(address: String) {
        context.homePrefs.edit { it[Keys.NIGHTLIGHT_ADDRESS] = address }
    }

    suspend fun clearNightlightAddress() {
        context.homePrefs.edit { it.remove(Keys.NIGHTLIGHT_ADDRESS) }
    }

    /** What Goodnight sets the nightlight to on this phone. */
    val nightlightGoodnight: Flow<NightlightState> = context.homePrefs.data.map { prefs ->
        prefs[Keys.NIGHTLIGHT_GOODNIGHT]
            ?.let { runCatching { json.decodeFromString(NightlightState.serializer(), it) }.getOrNull() }
            ?: NightlightState.GOODNIGHT
    }

    suspend fun setNightlightGoodnight(state: NightlightState) {
        context.homePrefs.edit {
            it[Keys.NIGHTLIGHT_GOODNIGHT] = json.encodeToString(NightlightState.serializer(), state.copy(on = true))
        }
    }

    suspend fun setQuickOn(serial: String, quickOn: QuickOn) {
        context.homePrefs.edit { prefs ->
            val all = decode(prefs[Keys.QUICK_ON]) { json.decodeFromString(quickOnSerializer, it) }
            prefs[Keys.QUICK_ON] = json.encodeToString(quickOnSerializer, all + (serial to quickOn))
        }
    }

    private fun <T> decode(raw: String?, parse: (String) -> Map<String, T>): Map<String, T> =
        raw?.let { runCatching { parse(it) }.getOrNull() }.orEmpty()

    companion object {
        const val MAX_NAME_LENGTH = 30
        const val HEARTS_FRESH_SECONDS = 24 * 3600.0
    }
}
