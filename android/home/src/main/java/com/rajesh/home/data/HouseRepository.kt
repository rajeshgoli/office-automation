package com.rajesh.home.data

import com.rajesh.oa.core.data.SettingsRepository
import com.rajesh.oa.core.net.HttpClientFactory
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withContext
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.io.IOException
import java.net.URLEncoder

/** The server refused this phone: it isn't enrolled, or its certificate was revoked. */
class DeviceNotAuthorizedException(code: Int) :
    IOException("This phone isn't enrolled with the server (HTTP $code)")

/** The server would not bring the garage door down without the user confirming it. */
class GarageConfirmNeededException(message: String) : IOException(message)

/** Client for the OA server's `/house` API. */
class HouseRepository(private val settingsRepository: SettingsRepository) {
    private val json = Json { ignoreUnknownKeys = true; coerceInputValues = true }
    private val encoder = Json { encodeDefaults = true }
    private val httpClientFactory = HttpClientFactory(settingsRepository)
    @Volatile private var client: OkHttpClient? = null
    /** The credentials [client] was built with; pairing again replaces them. */
    @Volatile private var clientIdentity: String? = null

    suspend fun snapshot(): HouseSnapshot =
        json.decodeFromString(HouseSnapshot.serializer(), request("house", body = null))

    /** Sets what a room does; the server acts on it straight away. */
    suspend fun setRoom(
        serial: String,
        mode: RoomMode? = null,
        targetTempF: Int? = null,
        warmUp: Boolean? = null,
    ) {
        post(
            "house/zones/${encode(serial)}/settings",
            buildJsonObject {
                if (mode != null) put("mode", mode.wire)
                if (targetTempF != null) put("target_temp_f", targetTempF)
                if (warmUp != null) put("warm_up", warmUp)
            },
        )
    }

    /** Runs a scene such as Goodnight. Parts that failed are listed in the outcome. */
    suspend fun runScene(id: String): SceneOutcome {
        val text = request("house/scenes/${encode(id)}", JsonObject(emptyMap()), allowPartial = true)
        val outcome = json.parseToJsonElement(text).jsonObject["outcome"]
            ?: return SceneOutcome()
        return json.decodeFromJsonElement(SceneOutcome.serializer(), outcome)
    }

    /** Sends hearts to the other phones. Returns their id. */
    suspend fun sendHearts(): HouseHearts {
        val text = request("house/hearts", JsonObject(emptyMap()))
        val hearts = json.parseToJsonElement(text).jsonObject["hearts"]
            ?: throw IOException("No hearts in the reply")
        return json.decodeFromJsonElement(HouseHearts.serializer(), hearts)
    }

    suspend fun history(serial: String, hours: Int = 24): ZoneHistory =
        json.decodeFromString(
            ZoneHistory.serializer(),
            request("house/zones/${encode(serial)}/history?hours=$hours", body = null),
        )

    suspend fun resumeZone(serial: String) {
        post("house/zones/${encode(serial)}/resume", JsonObject(emptyMap()))
    }

    suspend fun setDoorLock(unlock: Boolean) {
        post(
            "house/lock",
            buildJsonObject {
                put("action", if (unlock) "unlock" else "lock")
                put("confirm", unlock)
            },
        )
    }

    /**
     * [action] is open, close, stop, position (with [position]), light or lock_remotes (with [on]).
     * [confirm] says the user agreed to bring the door down; the server refuses that without it.
     */
    suspend fun garage(action: String, position: Int? = null, on: Boolean? = null, confirm: Boolean = false) {
        try {
            post(
                "house/garage",
                buildJsonObject {
                    put("action", action)
                    position?.let { put("position", it) }
                    on?.let { put("on", it) }
                    put("confirm", confirm)
                },
            )
        } catch (e: DeviceNotAuthorizedException) {
            throw e
        } catch (e: IOException) {
            // The door is higher than this phone last saw it, so the move
            // lowers it after all.
            if (e.message?.contains("needs confirm") == true) throw GarageConfirmNeededException(e.message!!)
            throw e
        }
    }

    suspend fun setPlug(id: String, on: Boolean) {
        post("house/plugs/${encode(id)}", buildJsonObject { put("on", on) })
    }

    /** Replaces every routine; returns them as saved, in time order. */
    suspend fun saveRoutines(routines: List<HouseRoutine>): List<HouseRoutine> {
        val body = buildJsonObject {
            put("routines", encoder.encodeToJsonElement(ListSerializer(HouseRoutine.serializer()), routines))
        }
        val text = request("house/routines", body)
        return json.decodeFromString(SavedRoutines.serializer(), text).routines
    }

    /** Pauses every routine, until the start of [until] (`YYYY-MM-DD`) if given, or resumes them. */
    suspend fun pauseRoutines(paused: Boolean, until: String?) {
        post(
            "house/routines/pause",
            buildJsonObject {
                put("paused", paused)
                if (until != null) put("until", until)
            },
        )
    }

    @kotlinx.serialization.Serializable
    private data class SavedRoutines(val routines: List<HouseRoutine> = emptyList())

    private suspend fun post(path: String, body: JsonObject) {
        request(path, body)
    }

    private suspend fun request(path: String, body: JsonObject?, allowPartial: Boolean = false): String {
        val serverUrl = settingsRepository.serverUrl.first().trimEnd('/')
        val identity = listOf(
            serverUrl,
            settingsRepository.deviceCertificateAlias.first(),
            settingsRepository.deviceCertificateChainPem.first().hashCode().toString(),
            settingsRepository.jwtToken.first().hashCode().toString(),
        ).joinToString("|")
        val cached = client
        val http = if (cached != null && clientIdentity == identity) {
            cached
        } else {
            httpClientFactory.create(
                connectTimeoutSeconds = 10,
                // Lock commands and scenes wait on the Philips cloud.
                readTimeoutSeconds = 45,
            ).also {
                client = it
                clientIdentity = identity
            }
        }

        val builder = Request.Builder().url("$serverUrl/$path")
        if (body != null) {
            builder.post(body.toString().toRequestBody(JSON_MEDIA_TYPE))
        }

        return withContext(Dispatchers.IO) {
            http.newCall(builder.build()).execute().use { response ->
                val text = response.body?.string().orEmpty()
                if (response.code in setOf(302, 401, 403)) {
                    throw DeviceNotAuthorizedException(response.code)
                }
                val parsed = runCatching { json.parseToJsonElement(text).jsonObject }.getOrNull()
                val error = parsed?.get("error")?.jsonPrimitive?.contentOrNull
                val ok = parsed?.get("ok")?.jsonPrimitive?.contentOrNull
                if (!response.isSuccessful || (ok == "false" && !allowPartial)) {
                    throw IOException(error ?: "HTTP ${response.code}")
                }
                text
            }
        }
    }

    private fun encode(segment: String): String =
        URLEncoder.encode(segment, "UTF-8").replace("+", "%20")

    private companion object {
        val JSON_MEDIA_TYPE = "application/json".toMediaType()
    }
}
