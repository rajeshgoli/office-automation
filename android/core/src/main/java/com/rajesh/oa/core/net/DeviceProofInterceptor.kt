package com.rajesh.oa.core.net

import okhttp3.HttpUrl
import okhttp3.Interceptor
import okhttp3.Request
import okhttp3.Response
import okio.Buffer
import java.security.KeyPair
import java.security.MessageDigest
import java.security.SecureRandom
import java.security.Signature
import java.security.interfaces.ECPublicKey
import java.security.interfaces.RSAPublicKey
import java.util.Base64

// Observe dual signatures only on normal device traffic. Pairing, updates,
// bearer-only clients and arbitrary destinations must not provision a key.
internal class DeviceProofInterceptor(
    private val origin: HttpUrl,
    private val app: String,
    private val device: KeyPair,
    private val loadKey: () -> AndroidProofKey,
) : Interceptor {
    private val random = SecureRandom()

    override fun intercept(chain: Interceptor.Chain): Response {
        val request = chain.request()
        val outgoing = try {
            sign(request)
        } catch (_: Exception) {
            request
        } catch (_: LinkageError) {
            request
        }
        // Never retry a control operation if the transport fails.
        return chain.proceed(outgoing)
    }

    private fun sign(request: Request): Request {
        val url = request.url
        if (!origin.isHttps || !url.isHttps || origin.host != url.host || origin.port != url.port) {
            return request
        }
        val path = url.encodedPath
        val eligible = when (app) {
            "office" -> path in officePaths || path.startsWith("/history/")
            "home" -> path == "/house" || path.startsWith("/house/")
            else -> false
        }
        if (!eligible) return request

        val body = request.body
        val bytes = when {
            request.method == "GET" && body == null -> ByteArray(0)
            request.method == "POST" && body != null -> {
                if (body.isDuplex() || body.isOneShot() || body.contentType()?.subtype != "json") return request
                val length = body.contentLength()
                if (length !in 0L..65_536L) return request
                val buffer = Buffer()
                body.writeTo(buffer)
                if (buffer.size != length) return request
                buffer.readByteArray()
            }
            else -> return request
        }

        // Bind the device algorithm into both signatures. Keep the original
        // v1 wire format for P-256 clients, including Home.
        val (version, algorithm) = when (val publicKey = device.public) {
            is RSAPublicKey -> {
                if (publicKey.modulus.bitLength() != 2048 || publicKey.encoded.size != 294) return request
                "v1-rsa" to "SHA256withRSA"
            }
            is ECPublicKey -> {
                if (publicKey.params.curve.field.fieldSize != 256 || publicKey.encoded.size != 91) return request
                "v1" to "SHA256withECDSA"
            }
            else -> return request
        }
        val key = loadKey()
        val encoder = Base64.getEncoder()
        val metadata = listOf(
            version, app, (System.currentTimeMillis() / 1000).toString(),
            encoder.encodeToString(ByteArray(18).also(random::nextBytes)),
            encoder.encodeToString(device.public.encoded), key.publicKey,
        ).joinToString(".")
        val target = path + (url.encodedQuery?.let { "?$it" } ?: "")
        val digest = encoder.encodeToString(MessageDigest.getInstance("SHA-256").digest(bytes))
        val message = listOf("OA-ANDROID-REQUEST-V1", metadata, request.method, target, digest).joinToString("\n")
        val signer = Signature.getInstance(algorithm)
        signer.initSign(device.private)
        signer.update(message.toByteArray(Charsets.UTF_8))
        val signature = encoder.encodeToString(signer.sign())
        return request.newBuilder()
            .header("X-OA-Device-Proof", "$metadata.$signature")
            .header("X-OA-ML-DSA-65", key.sign(message))
            .build()
    }

    companion object {
        private val officePaths = setOf(
            "/status", "/ws", "/hvac", "/hvac/temperature-bands", "/erv", "/blinds", "/presence",
        )
    }
}
