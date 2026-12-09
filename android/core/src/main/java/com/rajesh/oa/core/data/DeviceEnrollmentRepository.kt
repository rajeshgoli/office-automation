package com.rajesh.oa.core.data

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import com.rajesh.oa.core.net.HttpClientFactory
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.bouncycastle.asn1.x500.X500Name
import org.bouncycastle.openssl.jcajce.JcaPEMWriter
import org.bouncycastle.operator.jcajce.JcaContentSignerBuilder
import org.bouncycastle.pkcs.PKCS10CertificationRequest
import org.bouncycastle.pkcs.jcajce.JcaPKCS10CertificationRequestBuilder
import java.io.StringWriter
import java.net.URI
import java.security.KeyPair
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.util.UUID

@Serializable
data class DeviceEnrollmentRequest(
    @SerialName("pairing_code") val pairingCode: String,
    @SerialName("csr_pem") val csrPem: String,
    @SerialName("public_key_pem") val publicKeyPem: String,
)

@Serializable
data class DeviceEnrollmentResponse(
    @SerialName("device_id") val deviceId: String,
    @SerialName("device_name") val deviceName: String,
    @SerialName("pairing_code") val pairingCode: String,
    @SerialName("certificate_pem") val certificatePem: String,
    @SerialName("certificate_chain_pem") val certificateChainPem: String,
    @SerialName("expires_at") val expiresAt: String,
)

data class DeviceEnrollmentResult(
    val alias: String,
    val deviceId: String,
    val deviceName: String,
    val pairingCode: String,
    val expiresAt: String,
)

class DeviceEnrollmentRepository(
    private val settingsRepository: SettingsRepository,
) {
    private val json = Json { ignoreUnknownKeys = true; coerceInputValues = true }
    private val httpClientFactory = HttpClientFactory(settingsRepository)

    suspend fun enrollDevice(
        pairingUrl: String,
        pairingCode: String,
        deviceName: String,
    ): DeviceEnrollmentResult = withContext(Dispatchers.IO) {
        validatePairingUrl(pairingUrl)
        val alias = "office-device-${UUID.randomUUID()}"
        val keyPair = generateKeyPair(alias)
        try {
            val requestBody = DeviceEnrollmentRequest(
                pairingCode = pairingCode.trim(),
                csrPem = buildCsrPem(keyPair, deviceName.trim()),
                publicKeyPem = buildPublicKeyPem(keyPair),
            )
            val request = Request.Builder()
                .url("${pairingUrl.trimEnd('/')}/complete")
                .post(
                    json.encodeToString(DeviceEnrollmentRequest.serializer(), requestBody)
                        .toRequestBody("application/json".toMediaType()),
                )
                .build()

            val response = httpClientFactory.create(
                includeBearerAuth = false,
                connectTimeoutSeconds = 10,
                readTimeoutSeconds = 20,
            )
                .newCall(request)
                .execute()

            response.use { result ->
                val body = result.body?.string().orEmpty()
                if (!result.isSuccessful) {
                    val error = runCatching {
                        json.parseToJsonElement(body).jsonObject["error"]?.jsonPrimitive?.content
                    }.getOrNull()
                    throw IllegalStateException(error ?: body.ifBlank { "HTTP ${result.code}" })
                }

                val payload = json.decodeFromString(DeviceEnrollmentResponse.serializer(), body)
                settingsRepository.saveDeviceCertificateChainPem(payload.certificateChainPem)
                settingsRepository.saveDeviceCertificateAlias(alias)
                settingsRepository.clearDevicePrivateKeyPkcs8()
                return@withContext DeviceEnrollmentResult(
                    alias = alias,
                    deviceId = payload.deviceId,
                    deviceName = payload.deviceName,
                    pairingCode = payload.pairingCode,
                    expiresAt = payload.expiresAt,
                )
            }
        } catch (e: Exception) {
            clearDeviceCredential(alias)
            throw e
        }
    }

    private fun generateKeyPair(alias: String): KeyPair {
        deleteDeviceKey(alias)
        // RSA, not EC. With an Android Keystore EC key, Cloudflare's mTLS edge
        // drops the connection right after the handshake (the app reports "Read
        // error ... I/O error during system call"). EC keys were used in June and
        // again from July to December. Every EC device failed and every RSA
        // device works.
        val keyPairGenerator = KeyPairGenerator.getInstance(
            KeyProperties.KEY_ALGORITHM_RSA,
            ANDROID_KEYSTORE,
        )
        keyPairGenerator.initialize(
            KeyGenParameterSpec.Builder(
                alias,
                KeyProperties.PURPOSE_SIGN or KeyProperties.PURPOSE_VERIFY,
            )
                .setKeySize(2048)
                .setDigests(
                    KeyProperties.DIGEST_SHA256,
                    KeyProperties.DIGEST_SHA384,
                    KeyProperties.DIGEST_SHA512,
                )
                .setSignaturePaddings(
                    KeyProperties.SIGNATURE_PADDING_RSA_PKCS1,
                    KeyProperties.SIGNATURE_PADDING_RSA_PSS,
                )
                .setUserAuthenticationRequired(false)
                .build(),
        )
        return keyPairGenerator.generateKeyPair()
    }

    private fun buildCsrPem(keyPair: KeyPair, deviceName: String): String {
        val subject = X500Name("CN=${deviceName.ifBlank { "Office Automate Device" }}")
        val builder = JcaPKCS10CertificationRequestBuilder(subject, keyPair.public)
        val signer = JcaContentSignerBuilder("SHA256withRSA").build(keyPair.private)
        val csr: PKCS10CertificationRequest = builder.build(signer)
        val writer = StringWriter()
        JcaPEMWriter(writer).use { pemWriter ->
            pemWriter.writeObject(csr)
        }
        return writer.toString()
    }

    private fun buildPublicKeyPem(keyPair: KeyPair): String {
        val writer = StringWriter()
        JcaPEMWriter(writer).use { pemWriter ->
            pemWriter.writeObject(keyPair.public)
        }
        return writer.toString()
    }

    private suspend fun clearDeviceCredential(alias: String) {
        deleteDeviceKey(alias)
        settingsRepository.clearDeviceCertificateAlias()
        settingsRepository.clearDeviceCertificateChainPem()
        settingsRepository.clearDevicePrivateKeyPkcs8()
    }

    private fun deleteDeviceKey(alias: String) {
        runCatching {
            KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }.deleteEntry(alias)
        }
    }

    private fun validatePairingUrl(pairingUrl: String) {
        val uri = runCatching { URI(pairingUrl.trim()) }.getOrNull()
            ?: throw IllegalArgumentException("Pairing URL is not valid.")
        val scheme = uri.scheme?.lowercase()
        if (scheme == "https") {
            return
        }
        if (scheme == "http" && uri.host == LOCAL_PAIRING_HOST) {
            return
        }
        throw IllegalArgumentException(
            "HTTP pairing is only allowed for $LOCAL_PAIRING_HOST. Use the default pairing URL or an HTTPS endpoint.",
        )
    }

    private companion object {
        const val ANDROID_KEYSTORE = "AndroidKeyStore"
        const val LOCAL_PAIRING_HOST = "192.168.5.10"
    }
}
