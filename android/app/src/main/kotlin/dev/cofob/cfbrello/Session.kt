package dev.cofob.cfbrello

import android.content.Context
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.annotation.VisibleForTesting
import androidx.core.content.edit
import dev.cofob.cfbrello.data.Api
import dev.cofob.cfbrello.data.ApiException
import dev.cofob.cfbrello.data.await
import dev.cofob.cfbrello.data.errorText
import dev.cofob.cfbrello.data.json
import java.security.GeneralSecurityException
import java.security.KeyStore
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.concurrent.TimeUnit
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import okhttp3.FormBody
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody
import okhttp3.RequestBody.Companion.toRequestBody

/** A server with an approval of the owner. */
class Account(val server: HttpUrl, val token: String)

/** The sign-in with OAuth in the browser, and the token of the server. */
class Session(context: Context) {
    private val preferences = context.getSharedPreferences("session", Context.MODE_PRIVATE)
    private val redirect = "${context.packageName}:/oauth"
    private val http = OkHttpClient.Builder().callTimeout(20, TimeUnit.SECONDS).build()
    private val mutable = MutableStateFlow(load())
    val account: StateFlow<Account?> = mutable.asStateFlow()

    /** The last server, also after a sign-out. */
    val lastServer: String get() = preferences.getString(SERVER, null).orEmpty()

    /** The token goes only to its own server, also after a redirect. */
    val client: OkHttpClient = OkHttpClient.Builder()
        .readTimeout(60, TimeUnit.SECONDS)
        .writeTimeout(60, TimeUnit.SECONDS)
        .addNetworkInterceptor { chain ->
            val request = chain.request()
            val account = mutable.value
            val own = account != null && account.server.host == request.url.host && account.server.port == request.url.port &&
                account.server.scheme == request.url.scheme
            chain.proceed(if (own) request.newBuilder().header("Authorization", "Bearer ${account.token}").build() else request)
        }
        .build()

    fun api(): Api? = mutable.value?.let { Api(client, it.server) }

    @Serializable
    private data class Metadata(
        val authorizationEndpoint: String,
        val tokenEndpoint: String,
        val registrationEndpoint: String,
        val cfbrelloAppApi: Int = 0,
    )

    @Serializable
    private data class Registration(val clientName: String, val redirectUris: List<String>)

    @Serializable
    private data class Client(val clientId: String)

    @Serializable
    private data class Token(val accessToken: String, val scope: String)

    /** What the sign-in needs after the way through the browser. The app can stop during this time. */
    @Serializable
    private data class Flow(val server: String, val client: String, val state: String, val verifier: String, val tokenEndpoint: String)

    /** Prepares a sign-in and returns the page for the browser. */
    suspend fun begin(address: String): HttpUrl {
        val server = parseServer(address) ?: throw ApiException(400, "This is not the address of a server")
        val metadata: Metadata = try {
            request(server.newBuilder().addPathSegments(".well-known/oauth-authorization-server").build(), null)
        } catch (error: ApiException) {
            throw if (error.status in 400..499) ApiException(error.status, NO_SERVER) else error
        }
        if (metadata.cfbrelloAppApi < 1) throw ApiException(400, "This server is too old for the app. Update it to version 0.3.0.")
        val name = "cfbrello for Android (${Build.MODEL})"
        val body = json.encodeToString(Registration(name, listOf(redirect)))
        val client: Client = request(own(server, metadata.registrationEndpoint), body.toRequestBody("application/json".toMediaType()))
        val flow = Flow(server.toString(), client.clientId, random(), random() + random(), own(server, metadata.tokenEndpoint).toString())
        preferences.edit(commit = true) { putString(FLOW, seal(json.encodeToString(flow))) }
        return own(server, metadata.authorizationEndpoint).newBuilder()
            .addQueryParameter("response_type", "code")
            .addQueryParameter("client_id", flow.client)
            .addQueryParameter("redirect_uri", redirect)
            .addQueryParameter("scope", "app")
            .addQueryParameter("state", flow.state)
            .addQueryParameter("code_challenge", encode(MessageDigest.getInstance("SHA-256").digest(flow.verifier.toByteArray())))
            .addQueryParameter("code_challenge_method", "S256")
            .build()
    }

    /** Ends the sign-in with the answer of the browser. */
    suspend fun finish(answer: (String) -> String?) {
        val flow = preferences.getString(FLOW, null)?.let(::open)?.let { json.decodeFromString<Flow>(it) }
        if (flow == null || answer("state") != flow.state) throw ApiException(400, "This sign-in is not valid anymore. Start it again.")
        preferences.edit { remove(FLOW) }
        val server = requireNotNull(flow.server.toHttpUrlOrNull())
        answer("iss")?.let { if (it.toHttpUrlOrNull() != server) throw ApiException(400, "The answer is from another server") }
        val code = answer("code") ?: throw ApiException(400, if (answer("error") == "access_denied") "You refused the access" else "The server refused the sign-in")
        val form = FormBody.Builder()
            .add("grant_type", "authorization_code")
            .add("code", code)
            .add("client_id", flow.client)
            .add("redirect_uri", redirect)
            .add("code_verifier", flow.verifier)
            .build()
        val token: Token = request(requireNotNull(flow.tokenEndpoint.toHttpUrlOrNull()), form)
        if (token.scope != "app") throw ApiException(400, "This server is too old for the app. Update it to version 0.3.0.")
        withContext(Dispatchers.IO) {
            preferences.edit(commit = true) {
                putString(SERVER, flow.server)
                putString(TOKEN, seal(token.accessToken))
            }
        }
        mutable.value = Account(server, token.accessToken)
    }

    /** Forgets the token. The server forgets it too, if there is a connection. */
    suspend fun signOut() {
        val account = mutable.value ?: return
        forget()
        val revoke = account.server.newBuilder().addPathSegments("oauth/revoke").build()
        try {
            http.newCall(Request.Builder().url(revoke).post(FormBody.Builder().add("token", account.token).build()).build()).await().close()
        } catch (_: ApiException) {
            // The owner can still end the access in the settings of the browser.
        }
    }

    /** Signs in without a browser, for tests. */
    @VisibleForTesting
    internal fun use(account: Account) {
        mutable.value = account
    }

    /** The server does not accept the token anymore. */
    fun forget() {
        preferences.edit { remove(TOKEN) }
        mutable.value = null
    }

    private fun load(): Account? {
        val server = preferences.getString(SERVER, null)?.toHttpUrlOrNull() ?: return null
        val token = preferences.getString(TOKEN, null)?.let(::open) ?: return null
        return Account(server, token)
    }

    private suspend inline fun <reified T> request(url: HttpUrl, body: RequestBody?): T {
        val response = http.newCall(Request.Builder().url(url).apply { if (body != null) post(body) }.build()).await()
        val text = withContext(Dispatchers.IO) { response.use { it.body.string() } }
        if (!response.isSuccessful) throw ApiException(response.code, errorText(text) ?: "The server answered with status ${response.code}")
        return try {
            json.decodeFromString<T>(text)
        } catch (_: IllegalArgumentException) {
            throw ApiException(400, NO_SERVER)
        }
    }

    /** The endpoints must be on the server that the person entered. */
    private fun own(server: HttpUrl, endpoint: String): HttpUrl =
        endpoint.toHttpUrlOrNull()?.takeIf { it.host == server.host && it.port == server.port && it.scheme == server.scheme }
            ?: throw ApiException(400, NO_SERVER)

    companion object {
        private const val SERVER = "server"
        private const val TOKEN = "token"
        private const val FLOW = "flow"
        private const val NO_SERVER = "There is no cfbrello at this address"

        /** Adds `https://` if it is missing. Only a debug build can use HTTP, and only on the device itself. */
        fun parseServer(address: String): HttpUrl? {
            val text = address.trim().let { if ("://" in it) it else "https://$it" }
            val url = text.toHttpUrlOrNull() ?: return null
            if (!url.isHttps && !(BuildConfig.DEBUG && url.host == "localhost")) return null
            return url.newBuilder().encodedPath("/").query(null).fragment(null).username("").password("").build()
        }
    }
}

private fun encode(bytes: ByteArray) = Base64.encodeToString(bytes, Base64.URL_SAFE or Base64.NO_WRAP or Base64.NO_PADDING)

private fun random() = encode(ByteArray(32).also { SecureRandom().nextBytes(it) })

private const val KEYSTORE = "AndroidKeyStore"
private const val KEY = "session"
private const val CIPHER = "AES/GCM/NoPadding"
private const val IV_SIZE = 12

private fun key(): SecretKey {
    val store = KeyStore.getInstance(KEYSTORE).apply { load(null) }
    (store.getKey(KEY, null) as? SecretKey)?.let { return it }
    val spec = KeyGenParameterSpec.Builder(KEY, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
        .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
        .build()
    return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE).apply { init(spec) }.generateKey()
}

private fun seal(text: String): String {
    val cipher = Cipher.getInstance(CIPHER).apply { init(Cipher.ENCRYPT_MODE, key()) }
    return encode(cipher.iv + cipher.doFinal(text.toByteArray()))
}

/** Null if the key is not there anymore, for example after a restore of the device. Then the person signs in again. */
private fun open(sealed: String): String? = try {
    val bytes = Base64.decode(sealed, Base64.URL_SAFE)
    val cipher = Cipher.getInstance(CIPHER)
    cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, bytes, 0, IV_SIZE))
    String(cipher.doFinal(bytes, IV_SIZE, bytes.size - IV_SIZE))
} catch (_: GeneralSecurityException) {
    null
}
