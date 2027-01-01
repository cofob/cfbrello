package dev.cofob.cfbrello.system

import androidx.test.core.app.ApplicationProvider
import androidx.work.WorkInfo
import androidx.work.WorkManager
import com.google.firebase.FirebaseApp
import com.google.firebase.messaging.FirebaseMessaging
import com.google.firebase.messaging.RemoteMessage
import dev.cofob.cfbrello.App
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class PushTest {
    private val app = ApplicationProvider.getApplicationContext<App>()

    @Test
    fun theServerNamesTheProject() {
        assertTrue(FirebaseApp.getApps(app).isEmpty())
        app.push.use(PushKeys("one", "1", "1:1:android:1", "key"))
        assertEquals("one", FirebaseApp.getInstance().options.projectId)
        assertFalse(FirebaseMessaging.getInstance().isAutoInitEnabled)
        app.push.use(PushKeys("two", "2", "1:2:android:2", "key"))
        assertEquals("two", FirebaseApp.getInstance().options.projectId)
    }

    @Test
    fun aMessageOnlyStartsASynchronization() {
        val service = Robolectric.buildService(PushService::class.java).create().get()
        service.onMessageReceived(RemoteMessage.Builder("any").build())
        val work = WorkManager.getInstance(app).getWorkInfosForUniqueWork("wake").get()
        assertEquals(listOf(false), work.map { it.state == WorkInfo.State.CANCELLED })
    }
}
