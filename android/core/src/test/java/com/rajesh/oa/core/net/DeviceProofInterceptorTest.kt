package com.rajesh.oa.core.net

import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Protocol
import okhttp3.Request
import okhttp3.RequestBody
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import okhttp3.ResponseBody.Companion.toResponseBody
import okio.BufferedSink
import org.bouncycastle.jce.provider.BouncyCastleProvider
import org.junit.Assert.*
import org.junit.Test
import java.io.IOException
import java.security.KeyFactory
import java.security.KeyPair
import java.security.KeyPairGenerator
import java.security.MessageDigest
import java.security.Signature
import java.security.spec.ECGenParameterSpec
import java.security.spec.PKCS8EncodedKeySpec
import java.security.spec.X509EncodedKeySpec
import java.util.Base64
import javax.crypto.KeyGenerator

class DeviceProofInterceptorTest {
    private val origin = "https://example.test/".toHttpUrl()
    private val device = KeyPairGenerator.getInstance("EC").apply {
        initialize(ECGenParameterSpec("secp256r1"))
    }.generateKeyPair()
    private val signingKey by lazy { AndroidProofKey.generate() }
    private val json = "application/json".toMediaType()
    private val post = Request.Builder().url("https://example.test/house/light%20one?mode=a%2Bb")
        .post("{}".toRequestBody(json)).build()

    private fun signed(
        request: Request,
        app: String = "home",
        pair: KeyPair = device,
        load: () -> AndroidProofKey = { signingKey },
    ): Request {
        val client = OkHttpClient.Builder()
            .addInterceptor(DeviceProofInterceptor(origin, app, pair, load))
            .addInterceptor { chain ->
                Response.Builder().request(chain.request()).protocol(Protocol.HTTP_1_1)
                    .code(200).message("OK").body("".toResponseBody()).build()
            }.build()
        return client.newCall(request).execute().use { it.request }
    }

    @Test fun signaturesCoverBothKeysAndTheExactRequest() {
        val sent = signed(post)
        assertSame(post.body, sent.body)
        val proof = sent.header("X-OA-Device-Proof")!!
        val signature = sent.header("X-OA-ML-DSA-65")!!
        val metadata = proof.substringBeforeLast('.')
        val fields = metadata.split('.')
        assertEquals(6, fields.size)
        assertEquals("v1", fields[0])
        assertEquals("home", fields[1])
        val decode = Base64.getDecoder()
        assertEquals(18, decode.decode(fields[3]).size)
        assertArrayEquals(device.public.encoded, decode.decode(fields[4]))
        assertEquals(signingKey.publicKey, fields[5])
        val digest = MessageDigest.getInstance("SHA-256").digest("{}".toByteArray())
        val message = "OA-ANDROID-REQUEST-V1\n$metadata\nPOST\n/house/light%20one?mode=a%2Bb\n" +
            Base64.getEncoder().encodeToString(digest)
        val ec = Signature.getInstance("SHA256withECDSA")
        ec.initVerify(device.public)
        ec.update(message.toByteArray())
        assertTrue(ec.verify(decode.decode(proof.substringAfterLast('.'))))
        val provider = BouncyCastleProvider()
        val pq = Signature.getInstance("ML-DSA-65", provider)
        pq.initVerify(KeyFactory.getInstance("ML-DSA-65", provider)
            .generatePublic(X509EncodedKeySpec(decode.decode(fields[5]))))
        pq.update(message.toByteArray())
        assertTrue(pq.verify(decode.decode(signature)))
        assertTrue(proof.length + signature.length < 8192)
        assertNotEquals(metadata, signed(post).header("X-OA-Device-Proof")!!.substringBeforeLast('.'))
    }

    @Test fun storedOfficeEcIdentitySignsWithTheOriginalCertificateKey() {
        val stored = device.private.encoded
        val identity = checkNotNull(selectClientIdentity(device.public, null) {
            KeyFactory.getInstance("EC").generatePrivate(PKCS8EncodedKeySpec(stored))
        })
        val request = Request.Builder().url(origin.resolve("/status")!!).build()
        val sent = signed(request, "office", identity)
        val proof = sent.header("X-OA-Device-Proof")!!
        val metadata = proof.substringBeforeLast('.')
        val fields = metadata.split('.')
        assertEquals("v1", fields[0])
        assertEquals("office", fields[1])
        assertArrayEquals(device.public.encoded, Base64.getDecoder().decode(fields[4]))
        assertNotNull(sent.header("X-OA-ML-DSA-65"))
        val digest = MessageDigest.getInstance("SHA-256").digest(ByteArray(0))
        val message = "OA-ANDROID-REQUEST-V1\n$metadata\nGET\n/status\n" + Base64.getEncoder().encodeToString(digest)
        val verifier = Signature.getInstance("SHA256withECDSA")
        verifier.initVerify(device.public)
        verifier.update(message.toByteArray())
        assertTrue(verifier.verify(Base64.getDecoder().decode(proof.substringAfterLast('.'))))
    }

    @Test fun clientIdentityPrefersKeystoreAndRequiresAnExistingPrivateKey() {
        val identity = selectClientIdentity(device.public, device.private) { error("unexpected fallback") }
        assertSame(device.private, identity?.private)
        assertNull(selectClientIdentity(device.public, null) { null })
    }

    @Test fun unsupportedEcSizeKeepsOriginalRequestWithoutProvisioning() {
        val other = KeyPairGenerator.getInstance("EC").apply {
            initialize(ECGenParameterSpec("secp384r1"))
        }.generateKeyPair()
        val request = Request.Builder().url(origin.resolve("/status")!!).build()
        assertSame(request, signed(request, "office", other) { throw AssertionError("unexpected key") })
    }

    @Test fun legacyOfficeClientBindsItsRsaKeyAndSignsTheExactRequest() {
        val rsa = KeyPairGenerator.getInstance("RSA").apply { initialize(2048) }.generateKeyPair()
        val request = post.newBuilder().url(origin.resolve("/hvac")!!).build()
        val sent = signed(request, "office", rsa)
        assertSame(request.body, sent.body)
        val proof = sent.header("X-OA-Device-Proof")!!
        val signature = sent.header("X-OA-ML-DSA-65")!!
        val metadata = proof.substringBeforeLast('.')
        val fields = metadata.split('.')
        assertEquals("v1-rsa", fields[0])
        assertEquals("office", fields[1])
        val decode = Base64.getDecoder()
        assertArrayEquals(rsa.public.encoded, decode.decode(fields[4]))
        assertEquals(signingKey.publicKey, fields[5])
        val bodyHash = MessageDigest.getInstance("SHA-256").digest("{}".toByteArray())
        val message = "OA-ANDROID-REQUEST-V1\n$metadata\nPOST\n/hvac\n" +
            Base64.getEncoder().encodeToString(bodyHash)
        val verifier = Signature.getInstance("SHA256withRSA")
        verifier.initVerify(rsa.public)
        verifier.update(message.toByteArray())
        assertTrue(verifier.verify(decode.decode(proof.substringAfterLast('.'))))
        val provider = BouncyCastleProvider()
        val pq = Signature.getInstance("ML-DSA-65", provider)
        pq.initVerify(KeyFactory.getInstance("ML-DSA-65", provider)
            .generatePublic(X509EncodedKeySpec(decode.decode(fields[5]))))
        pq.update(message.toByteArray())
        assertTrue(pq.verify(decode.decode(signature)))
        assertTrue(proof.length + signature.length < 8192)
    }

    @Test fun unsupportedRsaSizeKeepsOriginalRequestWithoutProvisioning() {
        val other = KeyPairGenerator.getInstance("RSA").apply { initialize(3072) }.generateKeyPair()
        val request = Request.Builder().url(origin.resolve("/status")!!).build()
        assertSame(request, signed(request, "office", other) { throw AssertionError("unexpected key") })
    }

    @Test fun signsOfficeReadsSocketAndCommandsAndHomeReads() {
        for (path in listOf("status", "ws", "history/sessions?day=1", "house")) {
            val request = Request.Builder().url(origin.resolve(path)!!).build()
            val app = if (path == "house") "home" else "office"
            assertTrue(signed(request, app).header("X-OA-Device-Proof")!!.startsWith("v1.$app."))
        }
        val command = post.newBuilder().url(origin.resolve("hvac/temperature-bands")!!).build()
        assertNotNull(signed(command, "office").header("X-OA-ML-DSA-65"))
    }

    @Test fun doesNotSignOffOriginUnrelatedOrUnsupportedBodies() {
        val oneShot = object : RequestBody() {
            override fun contentType() = json
            override fun isOneShot() = true
            override fun writeTo(sink: BufferedSink) = error("must not be read")
        }
        val excluded = listOf(
            "http://example.test/house", "https://other.test/house", "https://example.test:444/house",
            "/auth/device/start", "/deploy/home", "/apps/home/meta.json", "/housekeeping", "/status",
        ).map { post.newBuilder().url(origin.resolve(it)!!).build() } +
            listOf(oneShot, ByteArray(65_537).toRequestBody(json), "raw".toRequestBody()).map {
                post.newBuilder().post(it).build()
            }
        for (request in excluded) {
            assertSame(request, signed(request) { throw AssertionError("unexpected provisioning") })
        }
    }

    @Test fun optionalFailuresLeaveRequestIntactAndTransportOnlyRunsOnce() {
        assertSame(post, signed(post) { error("missing wrapping key") })
        assertSame(post, signed(post) { throw NoClassDefFoundError() })
        var attempts = 0
        val client = OkHttpClient.Builder()
            .addInterceptor(DeviceProofInterceptor(origin, "home", device) { signingKey })
            .addInterceptor {
                attempts++
                throw IOException("offline")
            }.build()
        assertThrows(IOException::class.java) { client.newCall(post).execute() }
        assertEquals(1, attempts)
    }

    @Test fun encryptedKeyRequiresTheOriginalDeviceAndWrapper() {
        val generator = KeyGenerator.getInstance("AES").apply { init(256) }
        val wrapping = generator.generateKey()
        val bytes = signingKey.seal(wrapping, "first")
        assertEquals(signingKey.publicKey, AndroidProofKey.open(wrapping, "first", bytes).publicKey)
        assertThrows(Exception::class.java) { AndroidProofKey.open(wrapping, "second", bytes) }
        assertThrows(Exception::class.java) { AndroidProofKey.open(generator.generateKey(), "first", bytes) }
        bytes[bytes.lastIndex] = (bytes.last().toInt() xor 1).toByte()
        assertThrows(Exception::class.java) { AndroidProofKey.open(wrapping, "first", bytes) }
    }
}
