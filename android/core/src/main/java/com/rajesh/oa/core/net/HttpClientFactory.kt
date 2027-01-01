package com.rajesh.oa.core.net

import android.util.Log
import android.util.Base64
import kotlinx.coroutines.flow.first
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.OkHttpClient
import okhttp3.logging.HttpLoggingInterceptor
import java.io.ByteArrayInputStream
import java.net.Socket
import java.security.KeyFactory
import java.security.KeyPair
import java.security.Principal
import java.security.KeyStore
import java.security.PrivateKey
import java.security.PublicKey
import java.security.SecureRandom
import java.security.cert.CertificateFactory
import java.security.cert.X509Certificate
import java.security.spec.InvalidKeySpecException
import java.security.spec.PKCS8EncodedKeySpec
import javax.net.ssl.SSLEngine
import javax.net.ssl.X509ExtendedKeyManager
import javax.net.ssl.TrustManagerFactory
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocketFactory
import javax.net.ssl.X509TrustManager

// Both Keystore and older app-stored enrollments can be EC or RSA. Use the
// same identity for TLS and request proofs, regardless of its storage location.
internal fun selectClientIdentity(
    certificateKey: PublicKey,
    keyStoreKey: PrivateKey?,
    loadStoredKey: () -> PrivateKey?,
): KeyPair? {
    val privateKey = keyStoreKey ?: loadStoredKey() ?: return null
    return KeyPair(certificateKey, privateKey)
}

class HttpClientFactory(
    private val settingsRepository: com.rajesh.oa.core.data.SettingsRepository,
) {
    suspend fun create(
        includeLogging: Boolean = false,
        includeBearerAuth: Boolean = true,
        connectTimeoutSeconds: Long = 10,
        readTimeoutSeconds: Long = 30,
    ): OkHttpClient {
        val builder = OkHttpClient.Builder()
            .followRedirects(false)
            .followSslRedirects(false)
            .connectTimeout(connectTimeoutSeconds, java.util.concurrent.TimeUnit.SECONDS)
            .readTimeout(readTimeoutSeconds, java.util.concurrent.TimeUnit.SECONDS)

        if (includeLogging) {
            builder.addInterceptor(
                HttpLoggingInterceptor().apply {
                    level = HttpLoggingInterceptor.Level.BASIC
                }
            )
        }

        val jwtToken = settingsRepository.jwtToken.first().trim()
        if (includeBearerAuth && jwtToken.isNotBlank()) {
            builder.addInterceptor { chain ->
                val request = chain.request().newBuilder()
                    .header("Authorization", "Bearer $jwtToken")
                    .build()
                chain.proceed(request)
            }
        }

        val alias = settingsRepository.deviceCertificateAlias.first().trim()
        val certificateChainPem = settingsRepository.deviceCertificateChainPem.first().trim()
        if (alias.isNotBlank() && certificateChainPem.isNotBlank()) {
            val legacyPrivateKeyPkcs8 = settingsRepository.devicePrivateKeyPkcs8()
            runCatching {
                loadClientCertificate(
                    alias = alias,
                    certificateChainPem = certificateChainPem,
                    legacyPrivateKeyPkcs8 = legacyPrivateKeyPkcs8,
                )
            }
                .onSuccess { sslConfig ->
                    sslConfig?.let { (sslSocketFactory, trustManager, device) ->
                        builder.sslSocketFactory(sslSocketFactory, trustManager)
                        if (includeBearerAuth) {
                            val context = settingsRepository.applicationContext
                            val app = when (context.packageName) {
                                "com.rajesh.officeclimate" -> "office"
                                "com.rajesh.home" -> "home"
                                else -> null
                            }
                            val origin = settingsRepository.serverUrl.first().toHttpUrlOrNull()
                            if (app != null && origin != null) {
                                builder.addInterceptor(
                                    DeviceProofInterceptor(origin, app, device) {
                                        AndroidProofStore.load(context.noBackupFilesDir, device.public)
                                    },
                                )
                            }
                        }
                    }
                }
                .onFailure { error ->
                    Log.w(TAG, "Unable to load enrolled device certificate", error)
                }
        }

        return builder.build().preferHybridTls()
    }

    private data class ClientCertificate(
        val socketFactory: SSLSocketFactory,
        val trustManager: X509TrustManager,
        val device: KeyPair,
    )

    private fun loadClientCertificate(
        alias: String,
        certificateChainPem: String,
        legacyPrivateKeyPkcs8: String,
    ): ClientCertificate? {
        val certificateChain = decodeCertificates(certificateChainPem)
        if (certificateChain.isEmpty()) {
            return null
        }
        val keyStore = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
        val device = selectClientIdentity(
            certificateChain.first().publicKey,
            loadPrivateKeyFromStore(keyStore, alias),
        ) { decodePrivateKey(legacyPrivateKeyPkcs8) } ?: return null

        val keyManager = SingleAliasKeyManager(
            alias = alias,
            privateKey = device.private,
            certificateChain = certificateChain.toTypedArray(),
        )

        val trustManagerFactory = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm()).apply {
            init(null as KeyStore?)
        }
        val trustManager = trustManagerFactory.trustManagers
            .filterIsInstance<X509TrustManager>()
            .singleOrNull()
            ?: return null

        val sslContext = SSLContext.getInstance("TLS").apply {
            init(
                arrayOf(keyManager),
                arrayOf(trustManager),
                SecureRandom(),
            )
        }

        return ClientCertificate(sslContext.socketFactory, trustManager, device)
    }

    private fun decodeCertificates(certificateChainPem: String): List<X509Certificate> {
        val certificateFactory = CertificateFactory.getInstance("X.509")
        return certificateFactory.generateCertificates(ByteArrayInputStream(certificateChainPem.toByteArray()))
            .filterIsInstance<X509Certificate>()
    }

    private fun decodePrivateKey(privateKeyPkcs8: String): PrivateKey? {
        if (privateKeyPkcs8.isBlank()) return null
        val keyBytes = runCatching { Base64.decode(privateKeyPkcs8, Base64.DEFAULT) }.getOrNull()
            ?: return null
        val spec = PKCS8EncodedKeySpec(keyBytes)
        for (algorithm in listOf("EC", "RSA")) {
            try {
                return KeyFactory.getInstance(algorithm).generatePrivate(spec)
            } catch (_: InvalidKeySpecException) {
            }
        }
        return null
    }

    private fun loadPrivateKeyFromStore(keyStore: KeyStore, alias: String): PrivateKey? =
        runCatching { keyStore.getKey(alias, null) as? PrivateKey }.getOrNull()

    private companion object {
        const val TAG = "HttpClientFactory"
        const val ANDROID_KEYSTORE = "AndroidKeyStore"
    }

    private class SingleAliasKeyManager(
        private val alias: String,
        private val privateKey: PrivateKey,
        private val certificateChain: Array<X509Certificate>,
    ) : X509ExtendedKeyManager() {
        private val certificateKeyType = certificateChain
            .firstOrNull()
            ?.publicKey
            ?.algorithm
            ?.uppercase()
            .orEmpty()

        override fun getClientAliases(keyType: String?, issuers: Array<out Principal>?): Array<String> =
            if (supportsKeyType(keyType)) arrayOf(alias) else emptyArray()

        override fun chooseClientAlias(
            keyType: Array<out String>?,
            issuers: Array<out Principal>?,
            socket: Socket?,
        ): String? = alias.takeIf { keyType.orEmpty().any(::supportsKeyType) }

        override fun getServerAliases(keyType: String?, issuers: Array<out Principal>?): Array<String>? =
            null

        override fun chooseServerAlias(
            keyType: String?,
            issuers: Array<out Principal>?,
            socket: Socket?,
        ): String? = null

        override fun getCertificateChain(requestedAlias: String?): Array<X509Certificate>? =
            certificateChain.takeIf { requestedAlias == alias }

        override fun getPrivateKey(requestedAlias: String?): PrivateKey? =
            privateKey.takeIf { requestedAlias == alias }

        override fun chooseEngineClientAlias(
            keyType: Array<out String>?,
            issuers: Array<out Principal>?,
            engine: SSLEngine?,
        ): String? = alias.takeIf { keyType.orEmpty().any(::supportsKeyType) }

        override fun chooseEngineServerAlias(
            keyType: String?,
            issuers: Array<out Principal>?,
            engine: SSLEngine?,
        ): String? = null

        private fun supportsKeyType(keyType: String?): Boolean {
            val requested = keyType?.uppercase().orEmpty()
            return when (certificateKeyType) {
                "EC", "ECDSA" -> requested == "EC" || requested == "ECDSA" || requested.startsWith("EC_")
                "RSA" -> requested == "RSA" || requested == "RSASSA-PSS" || requested.startsWith("RSA_")
                else -> requested == certificateKeyType
            }
        }
    }
}
