package dev.cofob.cfbrello.data

import androidx.room.Room
import androidx.test.core.app.ApplicationProvider
import java.io.File
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import okhttp3.Request
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeNotNull
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** The queue against a real server, see `scripts/test-server.sh`. */
@RunWith(RobolectricTestRunner::class)
class RepositoryTest {
    private lateinit var api: Api
    private lateinit var other: Api
    private lateinit var db: AppDatabase
    private lateinit var scope: CoroutineScope
    private lateinit var repository: Repository

    /** What happens to a request: the server does not get it, or the answer gets lost. */
    private var broken: ((Request) -> Broken?) = { null }

    private enum class Broken { Before, After }

    @Before
    fun start() = runBlocking {
        val url = System.getenv("CFBRELLO_TEST_URL")
        assumeNotNull(url)
        val token = System.getenv("CFBRELLO_TEST_TOKEN")!!
        val client = OkHttpClient.Builder().callTimeout(10, TimeUnit.SECONDS).addInterceptor { chain ->
            chain.proceed(chain.request().newBuilder().header("Authorization", "Bearer $token").build())
        }.build()
        val fragile = client.newBuilder().addInterceptor { chain ->
            val broken = broken(chain.request())
            if (broken == Broken.Before) throw IOException("No connection")
            chain.proceed(chain.request()).also { if (broken == Broken.After) { it.close(); throw IOException("Lost") } }
        }.build()
        api = Api(fragile, url!!.toHttpUrl())
        other = Api(client, url.toHttpUrl())
        db = Room.inMemoryDatabaseBuilder(ApplicationProvider.getApplicationContext(), AppDatabase::class.java).build()
        open()
        assertEquals(SyncResult.Done, repository.sync())
    }

    private fun open() {
        scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        repository = Repository(db.dao(), scope) { api }
    }

    @After
    fun stop() {
        if (::scope.isInitialized) scope.cancel()
        if (::db.isInitialized) db.close()
    }

    private val shown get() = repository.data.value.shown
    private val queue get() = repository.data.value.queue

    private fun sync() = runBlocking { repository.sync() }

    private fun card(title: String): Card = runBlocking {
        val id = temporaryId()
        repository.perform(CreateCard(id, INBOX, title))
        sync()
        shown.cards[repository.resolve(id)]!!
    }

    /** The state of the server must be the one that the app shows. */
    private fun assertSame() = runBlocking {
        assertEquals(emptyList<Pending>(), queue)
        val server = AppState().apply(other.get("/sync"))!!
        assertEquals(server.copy(revision = null), shown.copy(revision = null))
    }

    @Test
    fun changesWithoutAConnectionComeLater() = runBlocking {
        broken = { Broken.Before }
        val (board, open, done) = List(3) { temporaryId() }
        val (first, second, label) = List(3) { temporaryId() }
        repository.perform(CreateBoard(board, "Trip", Tone.Teal))
        repository.perform(CreateList(open, board, "Open"))
        repository.perform(CreateList(done, board, "Done"))
        repository.perform(UpdateList(done, ListPatch(collectsDone = true, color = Tone.Green)))
        repository.perform(CreateLabel(label, "Important", Tone.Red))
        repository.perform(CreateCard(first, open, "Tent", "Two people", "2027-05-01", listOf(label)))
        repository.perform(CreateCard(second, open, "Map"))
        repository.perform(MoveCard(second, open, first))
        val (list, item) = temporaryId() to temporaryId()
        repository.perform(CreateChecklist(list, first, "Shops"))
        repository.perform(EditChecklist(first, list, ChecklistEdit.Add(item, "Compare")))
        repository.perform(EditChecklist(first, list, ChecklistEdit.Add(temporaryId(), "Buy")))
        repository.perform(CheckItem(first, item, true))
        repository.perform(CreateComment(temporaryId(), first, "Green?", "2027-01-01T00:00:00Z"))
        repository.perform(UpdateCard(second, CardPatch(done = true)))
        assertEquals(SyncResult.Offline, repository.sync())
        assertEquals(listOf(second), shown.list(done)!!.cardIds)

        // The app stops and starts again before the connection comes back.
        val before = shown
        repository.flush()
        scope.cancel()
        open()
        repository.awaitLoaded()
        assertEquals(before, shown)

        broken = { null }
        assertEquals(SyncResult.Done, repository.sync())
        assertSame()
        val card = shown.cards[repository.resolve(first)]!!
        assertEquals(listOf("Compare" to true, "Buy" to false), card.checklists.single().items.map { it.text to it.done })
        assertEquals("Important" to "Green?", card.labels.single().name to card.discussion.single().body)
        assertEquals(1, shown.list(repository.resolve(done))!!.cardIds.size)
    }

    @Test
    fun aLostAnswerCreatesNothingTwice() {
        val card = card("Once")
        val list = temporaryId()
        for (op in listOf(
            CreateCard(temporaryId(), INBOX, "Lost"),
            CreateChecklist(list, card.id, "Plan"),
            CreateComment(temporaryId(), card.id, "Hello", "2027-01-01T00:00:00Z"),
        )) {
            broken = { if (it.method == "POST") Broken.After else null }
            repository.perform(op)
            assertEquals(SyncResult.Offline, sync())
            broken = { null }
            assertEquals(SyncResult.Done, sync())
        }
        broken = { if (it.method == "PUT") Broken.After else null }
        repository.perform(EditChecklist(card.id, repository.resolve(list), ChecklistEdit.Add(temporaryId(), "Step")))
        assertEquals(SyncResult.Offline, sync())
        broken = { null }
        sync()
        assertSame()
        val new = shown.cards[card.id]!!
        assertEquals(listOf(1, 1, 1), listOf(new.checklists.size, new.discussion.size, new.checklists[0].items.size))
        assertEquals(1, shown.cardsOf(shown.inbox!!).count { it.title == "Lost" })
    }

    @Test
    fun twoDevicesKeepBothDescriptions() = runBlocking {
        val card = card("Text")
        suspend fun conflict(own: String, foreign: String): Pending {
            val old = shown.cards[card.id]!!.description
            repository.perform(UpdateCard(card.id, CardPatch(description = own, title = "Title of $own"), old))
            other.send<_, Unit>("PATCH", "/cards/${card.id}", CardPatch(description = foreign))
            assertEquals(SyncResult.Done, repository.sync())
            return queue.single().also { assertEquals(foreign, it.otherText) }
        }
        repository.resolveText(conflict("mine", "theirs").seq, keepOwn = true)
        repository.sync()
        assertSame()
        assertEquals("mine", shown.cards[card.id]!!.description)
        repository.resolveText(conflict("mine 2", "theirs 2").seq, keepOwn = false)
        repository.sync()
        assertSame()
        assertEquals("theirs 2" to "Title of mine 2", shown.cards[card.id]!!.let { it.description to it.title })
        // The same text at both places is no conflict.
        repository.perform(UpdateCard(card.id, CardPatch(description = "same"), "theirs 2"))
        other.send<_, Unit>("PATCH", "/cards/${card.id}", CardPatch(description = "same"))
        repository.sync()
        assertSame()
    }

    @Test
    fun refusedChangesDoNotStopTheOthers() = runBlocking {
        val gone = card("Gone")
        broken = { Broken.Before }
        repository.perform(CreateComment(temporaryId(), gone.id, "Lost", "2027-01-01T00:00:00Z"))
        repository.perform(CreateCard(temporaryId(), INBOX, " "))
        repository.perform(CreateCard(temporaryId(), INBOX, "Good"))
        other.send<_, Unit>("PATCH", "/cards/${gone.id}", CardPatch(archived = true))
        other.delete("/cards/${gone.id}")
        // No other card gets the ID of the deleted one, so the comment cannot go there.
        val new = other.post<Card>("/cards", JsonObject(mapOf("list_id" to JsonPrimitive(1), "title" to JsonPrimitive("Other"))))
        assertNotEquals(gone.id, new.id)
        Thread.sleep(1100)
        broken = { null }
        assertEquals(SyncResult.Done, repository.sync())
        assertEquals(1, shown.cardsOf(shown.inbox!!).count { it.title == "Good" })
        assertEquals("The name is empty", queue.map { it.error }.last())
        queue.forEach { repository.discard(it.seq) }
        repository.sync()
        assertSame()
    }

    @Test
    fun sortedListsHaveTheSameOrderOnTheServer() = runBlocking {
        val first = card("First")
        val second = card("Second")
        for (sort in listOf(Sort.Newest, Sort.Oldest, Sort.Due, Sort.Manual)) {
            repository.perform(UpdateList(INBOX, ListPatch(sortCards = sort)))
            repository.perform(UpdateCard(second.id, CardPatch(due = "2027-01-05")))
            val own = shown.cardsOf(shown.inbox!!).map { it.id }
            assertEquals(SyncResult.Done, repository.sync())
            assertSame()
            if (sort != Sort.Manual) assertEquals(own, shown.inbox!!.cardIds)
            val order = shown.inbox!!.cardIds.filter { it == first.id || it == second.id }
            assertEquals(if (sort == Sort.Newest || sort == Sort.Due) listOf(second.id, first.id) else listOf(first.id, second.id), order)
        }
    }

    @Test
    fun uploadsHaveTheirOwnQueue() = runBlocking {
        val card = card("Files")
        val file = File.createTempFile("upload", ".png").apply { writeBytes(ByteArray(200_000) { it.toByte() }) }
        val id = temporaryId()
        repository.perform(UploadFile(id, card.id, "Photo ü.png", "image/png", file.length(), file.path))
        repository.perform(UpdateCard(card.id, CardPatch(cover = id)))
        repository.perform(UpdateCard(card.id, CardPatch(title = "Later")))
        broken = { if ("attachments" in it.url.encodedPath) Broken.After else null }
        assertEquals(SyncResult.Offline, repository.upload())
        broken = { null }
        assertEquals(SyncResult.Done, repository.upload())
        assertEquals(SyncResult.Done, repository.sync())
        assertSame()
        val new = shown.cards[card.id]!!
        assertEquals(listOf("Photo ü.png", "image/png", 200_000L), new.files.single().let { listOf(it.name, it.mime, it.size) })
        assertEquals(new.files.single().id, new.cover)
        assertTrue(!file.exists())
        repository.perform(DeleteFile(card.id, new.files.single().id))
        repository.sync()
        assertSame()
        assertNull(shown.cards[card.id]!!.cover)
    }

    @Test
    fun aCommentCanHaveFiles() = runBlocking {
        val card = card("Comment")
        fun file() = File.createTempFile("upload", ".txt").apply { writeText("text") }
        val (first, second) = file() to file()
        val comment = temporaryId()
        repository.perform(CreateComment(comment, card.id, "", "2027-01-01T00:00:00Z", withFiles = true))
        repository.perform(UploadFile(temporaryId(), card.id, "a.txt", "text/plain", 4, first.path, comment))
        // The comment must be on the server before its file.
        assertEquals(SyncResult.Done, repository.upload())
        assertTrue(first.exists())
        assertEquals(SyncResult.Done, repository.sync())
        assertEquals(SyncResult.Done, repository.upload())
        assertEquals(SyncResult.Done, repository.sync())
        assertSame()
        val new = shown.cards[card.id]!!
        assertEquals(new.discussion.single().id, new.files.single().commentId)
        // A file that waits goes away with its comment.
        repository.perform(UploadFile(temporaryId(), card.id, "b.txt", "text/plain", 4, second.path, new.discussion.single().id))
        repository.perform(DeleteComment(card.id, new.discussion.single().id))
        assertTrue(!second.exists())
        assertEquals(emptyList<Attachment>(), shown.cards[card.id]!!.files)
        repository.sync()
        assertEquals(SyncResult.Done, repository.upload())
        assertSame()
    }

    @Test
    fun anUpdateOfTheAppLoadsAllCardsAgain() = runBlocking {
        val card = card("Before the update")
        // The server sends this one again anyway, because it changes.
        val waiting = card("Waits")
        repository.perform(CreateComment(temporaryId(), card.id, "Mine", "2027-01-01T00:00:00Z"))
        sync()
        broken = { Broken.Before }
        repository.perform(UpdateCard(waiting.id, CardPatch(title = "New title")))
        repository.flush()
        scope.cancel()
        // Version 0.4.0 stored no people.
        val dao = db.dao()
        val state = json.decodeFromString<JsonObject>(dao.text("state")!!)
        dao.save(TextRow("state", JsonObject(state - setOf("user", "people", "members", "teams")).toString()))
        val old = json.decodeFromString<Card>(dao.cards().single { it.id == card.id }.json)
        dao.save(listOf(CardRow(card.id, json.encodeToString(old.copy(discussion = old.discussion.map { it.copy(author = null) })))))
        open()
        repository.awaitLoaded()
        assertNull(shown.cards[card.id]!!.discussion.single().author)

        broken = { null }
        assertEquals(SyncResult.Done, repository.sync())
        assertSame()
        assertEquals("New title", shown.cards[waiting.id]!!.title)
        assertTrue(shown.isMine(shown.cards[card.id]!!.discussion.single()))
    }

    @Test
    fun typingSendsOnlyTheLastText() {
        val card = card("Typing")
        broken = { Broken.Before }
        for (text in listOf("a", "ab", "abc")) {
            repository.perform(UpdateCard(card.id, CardPatch(description = text), shown.cards[card.id]!!.description))
        }
        assertEquals("" to "abc", (queue.single().op as UpdateCard).let { it.oldDescription to it.patch.description })
        broken = { null }
        sync()
        assertSame()
    }

    @Test
    fun boardsListsAndPreferences() = runBlocking {
        val board = temporaryId()
        repository.perform(CreateBoard(board, "Home", Tone.Blue))
        val lists = List(3) { temporaryId() }
        lists.forEach { repository.perform(CreateList(it, board, "List $it")) }
        repository.perform(MoveList(lists[2], lists[0]))
        repository.perform(UpdateBoard(board, BoardPatch(starred = true, style = Look.Mesh, dim = 30)))
        repository.perform(SetPreferences(JsonObject(mapOf("accent" to JsonPrimitive("pink"), "still" to JsonPrimitive(true)))))
        repository.sync()
        assertSame()
        assertEquals(Tone.Pink, shown.preferences.accent)
        // Another device changes another field.
        broken = { Broken.Before }
        repository.perform(SetPreferences(JsonObject(mapOf("still" to JsonPrimitive(false)))))
        other.send<_, Unit>("PUT", "/preferences", Preferences(accent = Tone.Red, still = true))
        broken = { null }
        repository.sync()
        assertSame()
        assertEquals(Tone.Red to false, shown.preferences.let { it.accent to it.still })
        repository.perform(UpdateBoard(repository.resolve(board), BoardPatch(archived = true)))
        repository.sync()
        assertSame()
    }

    @Test
    fun teamsWorkWithoutAConnection() = runBlocking {
        val body = JsonObject(mapOf("name" to JsonPrimitive("Band"), "color" to JsonPrimitive("blue")))
        val team = other.post<Team>("/teams", body).id
        sync()
        val me = shown.user!!.id
        assertTrue(shown.teams.any { it.id == team && it.admin })
        broken = { Broken.Before }
        val (board, list, label, card) = List(4) { temporaryId() }
        listOf(
            CreateBoard(board, "Songs", Tone.Blue, team),
            CreateList(list, board, "Open"),
            CreateLabel(label, "Loud", Tone.Red, team),
            CreateCard(card, list, "Song", labelIds = listOf(label)),
            UpdateCard(card, CardPatch(assigneeIds = listOf(me))),
            CreateComment(temporaryId(), card, "Hello @owner", ""),
            WatchCard(card, false),
        ).forEach(repository::perform)
        sync()
        broken = { null }
        assertEquals(SyncResult.Done, sync())
        assertSame()
        val saved = shown.cards[repository.resolve(card)]!!
        assertEquals(listOf(me) to team, saved.assignees.map { it.id } to saved.labels.single().teamId)
        assertTrue(!saved.watching && shown.isMine(saved.discussion.single()))
        assertEquals(listOf(me), shown.peopleOf(repository.resolve(board)).map { it.id })
        // The server decides about the boards of a team.
        assertEquals(Role.Admin, shown.board(repository.resolve(board))!!.role)
    }
}
