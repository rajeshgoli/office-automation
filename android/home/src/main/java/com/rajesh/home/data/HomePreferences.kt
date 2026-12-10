package com.rajesh.home.data

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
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
    val roomMode: RoomMode get() = RoomMode.fromWire(mode).takeIf { it != RoomMode.Off } ?: RoomMode.Auto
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
    }
}
