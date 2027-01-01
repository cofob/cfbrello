package dev.cofob.cfbrello.system

import android.annotation.SuppressLint
import android.content.Context
import androidx.core.content.edit
import com.google.firebase.FirebaseApp
import com.google.firebase.FirebaseOptions
import com.google.firebase.messaging.FirebaseMessaging
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import dev.cofob.cfbrello.App
import dev.cofob.cfbrello.app
import dev.cofob.cfbrello.data.ApiException
import dev.cofob.cfbrello.data.json
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.Serializable

/** The project of Firebase that the server uses. */
@Serializable
data class PushKeys(val projectId: String, val senderId: String, val appId: String, val apiKey: String)

@Serializable
private data class Device(val id: String)

/**
 * Firebase wakes the app when there is a new notification. The message has no content: the app gets everything from its
 * own server. Without Firebase on the server or on the device, [SyncWorker] still looks every 15 minutes.
 */
class Push(private val app: App) {
    private val preferences = app.getSharedPreferences("push", Context.MODE_PRIVATE)
    private val mutable = MutableStateFlow(preferences.getBoolean(ACTIVE, false))
    private val lock = Mutex()

    /** The server knows this device. */
    val isActive: StateFlow<Boolean> = mutable.asStateFlow()

    /** A message can start the app, and then Firebase must be ready. */
    fun start() {
        preferences.getString(KEYS, null)?.let { use(json.decodeFromString<PushKeys>(it)) }
    }

    /** Registers this device, or takes it away if the person does not want notifications. */
    suspend fun update() = lock.withLock {
        val api = app.session.api() ?: return@withLock setActive(false)
        try {
            if (!app.settings.values.value.notify || !app.canNotify()) {
                if (isActive.value) api.delete("/push")
                return@withLock setActive(false)
            }
            val keys = api.get<PushKeys>("/push?package=${app.packageName}")
            use(keys)
            preferences.edit { putString(KEYS, json.encodeToString(keys)) }
            // The answer comes to PushService. It fails on a device without the services of Google.
            FirebaseMessaging.getInstance().register().addOnFailureListener { setActive(false) }
        } catch (error: ApiException) {
            // This server has no Firebase, or is older.
            if (error.status == 404) setActive(false)
        }
    }

    /** Tells the server how to wake this device. */
    suspend fun register(id: String) {
        try {
            app.session.api()?.send<_, Unit>("PUT", "/push", Device(id)) ?: return
            setActive(true)
        } catch (_: ApiException) {
            // The next start of the app tries again.
        }
    }

    /** Another server can have another project. */
    internal fun use(keys: PushKeys) {
        val options = FirebaseOptions.Builder()
            .setProjectId(keys.projectId)
            .setGcmSenderId(keys.senderId)
            .setApplicationId(keys.appId)
            .setApiKey(keys.apiKey)
            .build()
        val old = FirebaseApp.getApps(app).find { it.name == FirebaseApp.DEFAULT_APP_NAME }
        if (old?.options == options) return
        old?.delete()
        FirebaseApp.initializeApp(app, options)
    }

    private fun setActive(active: Boolean) {
        mutable.value = active
        preferences.edit { putBoolean(ACTIVE, active) }
    }

    private companion object {
        const val KEYS = "keys"
        const val ACTIVE = "active"
    }
}

// The check knows only the old tokens. Installation IDs come to onRegistered.
@SuppressLint("MissingFirebaseInstanceTokenRefresh")
class PushService : FirebaseMessagingService() {
    override fun onRegistered(installationId: String) {
        app.scope.launch { app.push.register(installationId) }
    }

    override fun onMessageReceived(message: RemoteMessage) {
        // On the screen, the stream of changes is faster.
        if (!app.isVisible) SyncWorker.wake(this)
    }
}
