package com.rajesh.home.data

import com.rajesh.oa.core.data.SettingsRepository
import com.rajesh.oa.core.net.HttpClientFactory
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withContext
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

/** Client for the OA server's `/house` API. */
class HouseRepository(private val settingsRepository: SettingsRepository) {
    private val json = Json { ignoreUnknownKeys = true; coerceInputValues = true }
    private val httpClientFactory = HttpClientFactory(settingsRepository)
    @Volatile private var client: OkHttpClient? = null

    suspend fun snapshot(): HouseSnapshot =
        json.decodeFromString(HouseSnapshot.serializer(), request("house", body = null))

    suspend fun setZoneMode(serial: String, mode: String, setpointC: Double? = null) {
        post(
            "house/zones/${encode(serial)}/mode",
            buildJsonObject {
                put("mode", mode)
                if (setpointC != null) put("setpoint_c", setpointC)
            },
        )
    }

    /** Partial settings update; `sensor_mac: ""` unpairs the monitor. */
    suspend fun updateZoneSettings(serial: String, update: JsonObject) {
        post("house/zones/${encode(serial)}/settings", update)
    }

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

    suspend fun renameSensor(mac: String, name: String) {
        post("house/sensors/${encode(mac)}", buildJsonObject { put("name", name) })
    }

    private suspend fun post(path: String, body: JsonObject) {
        request(path, body)
    }

    private suspend fun request(path: String, body: JsonObject?): String {
        val serverUrl = settingsRepository.serverUrl.first().trimEnd('/')
        val http = client ?: httpClientFactory.create(
            connectTimeoutSeconds = 10,
            // Lock commands wait on the Philips cloud.
            readTimeoutSeconds = 30,
        ).also { client = it }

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
                if (!response.isSuccessful || ok == "false") {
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
