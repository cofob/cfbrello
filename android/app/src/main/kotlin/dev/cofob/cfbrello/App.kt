package dev.cofob.cfbrello

import android.app.Application
import android.content.Context
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import androidx.work.Configuration
import coil3.ImageLoader
import coil3.SingletonImageLoader
import coil3.network.okhttp.OkHttpNetworkFetcherFactory
import coil3.request.crossfade
import dev.cofob.cfbrello.data.AppDatabase
import dev.cofob.cfbrello.data.Repository
import dev.cofob.cfbrello.data.SyncResult
import dev.cofob.cfbrello.system.Push
import dev.cofob.cfbrello.system.SyncWorker
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlin.coroutines.resume
import okhttp3.Request
import okhttp3.Response
import okhttp3.sse.EventSource
import okhttp3.sse.EventSourceListener
import okhttp3.sse.EventSources
import java.util.concurrent.TimeUnit

class App : Application(), SingletonImageLoader.Factory, Configuration.Provider {
    override val workManagerConfiguration = Configuration.Builder().build()

    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    lateinit var session: Session
        private set
    lateinit var repository: Repository
        private set
    lateinit var settings: Settings
        private set
    lateinit var push: Push
        private set

    private val mutableOnline = MutableStateFlow(true)

    /** False while the server does not answer. */
    val online: StateFlow<Boolean> = mutableOnline.asStateFlow()
    private var listening: Job? = null

    /** The app is on the screen. */
    val isVisible get() = listening?.isActive == true

    override fun onCreate() {
        super.onCreate()
        session = Session(this)
        settings = Settings(this)
        push = Push(this).apply { start() }
        repository = Repository(AppDatabase.open(this).dao(), scope) { session.api() }
        ProcessLifecycleOwner.get().lifecycle.addObserver(
            object : DefaultLifecycleObserver {
                override fun onStart(owner: LifecycleOwner) = listen()

                override fun onStop(owner: LifecycleOwner) {
                    listening?.cancel()
                    if (repository.data.value.queue.any { it.isReady }) SyncWorker.runSoon(this@App)
                }
            },
        )
        scope.launch {
            repository.awaitLoaded()
            // Each new change goes to the server at once.
            repository.data.map { data -> data.queue.filter { it.isReady }.map { it.seq to it.op } }.distinctUntilChanged().collect { waiting ->
                if (waiting.isNotEmpty() && listening?.isActive == true) scope.launch { synchronize() }
            }
        }
        SyncWorker.schedule(this)
    }

    /** Gets and sends all changes. */
    suspend fun synchronize(): SyncResult {
        // The first step also finds out whether another person is signed in now.
        val result = repository.sync().let { if (it == SyncResult.Done) repository.upload() else it }
        if (result == SyncResult.SignedOut && session.account.value != null) session.forget()
        mutableOnline.value = result != SyncResult.Offline
        return result
    }

    /** While the app is on the screen, the server tells about each change. */
    fun listen() {
        listening?.cancel()
        listening = scope.launch {
            launch {
                // Also after each return to the app, because the permission can change in the settings of Android.
                combine(session.account, settings.values.map { it.notify }.distinctUntilChanged()) { _, _ -> }.collect { push.update() }
            }
            session.account.collect { account ->
                if (account == null) return@collect
                var pause = FIRST_PAUSE
                while (session.account.value === account) {
                    pause = if (synchronize() == SyncResult.Done && stream()) FIRST_PAUSE else (pause * 2).coerceAtMost(LAST_PAUSE)
                    delay(pause)
                }
            }
        }
    }

    /** Returns when the stream ends. The result is false if it never started. */
    private suspend fun stream(): Boolean {
        val api = session.api() ?: return false
        val after = repository.data.value.base.revision ?: 0
        val client = api.http.newBuilder().readTimeout(STREAM_SECONDS, TimeUnit.SECONDS).build()
        val request = Request.Builder().url(api.url("/events?after=$after")).build()
        return suspendCancellableCoroutine { continuation ->
            var opened = false
            fun end() {
                if (continuation.isActive) continuation.resume(opened)
            }
            val source = EventSources.createFactory(client).newEventSource(
                request,
                object : EventSourceListener() {
                    override fun onOpen(eventSource: EventSource, response: Response) {
                        opened = true
                    }

                    override fun onEvent(eventSource: EventSource, id: String?, type: String?, data: String) {
                        val revision = id?.toLongOrNull() ?: return
                        // The own changes are here already.
                        if (revision > (repository.data.value.base.revision ?: 0)) scope.launch { synchronize() }
                    }

                    override fun onClosed(eventSource: EventSource) = end()

                    override fun onFailure(eventSource: EventSource, t: Throwable?, response: Response?) = end()
                },
            )
            continuation.invokeOnCancellation { source.cancel() }
        }
    }

    suspend fun signOut() {
        session.signOut()
        repository.clear()
        // The next person has other boards and other notifications.
        settings.change { it.copy(lastBoard = null, lastNotice = 0) }
    }

    /** Pictures of the server need the token. */
    override fun newImageLoader(context: Context): ImageLoader = ImageLoader.Builder(context)
        .components { add(OkHttpNetworkFetcherFactory(callFactory = { session.client })) }
        .crossfade(true)
        .build()

    private companion object {
        const val FIRST_PAUSE = 500L
        const val LAST_PAUSE = 30_000L
        const val STREAM_SECONDS = 90L
    }
}

val Context.app get() = applicationContext as App
