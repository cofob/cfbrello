package dev.cofob.cfbrello.data

import androidx.room.Room
import androidx.test.core.app.ApplicationProvider
import java.util.concurrent.CopyOnWriteArrayList
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import okhttp3.OkHttpClient
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** Several people on one device and on one board. */
@RunWith(RobolectricTestRunner::class)
class PeopleTest {
    private val server = MockWebServer()
    private val changes = CopyOnWriteArrayList<String>()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private lateinit var db: AppDatabase
    private lateinit var repository: Repository
    private val anna = User(2, "Anna", "anna")

    /** Who is signed in. Null is a server from the time of one person. */
    private var user: User? = User(1, "Owner", "owner")
    private var broken = false

    @Before
    fun start() {
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                if (request.method != "GET") {
                    if (broken) return MockResponse(503)
                    changes += "${user?.id} ${request.url.encodedPath}"
                    return MockResponse(body = """{"id":7}""")
                }
                val full = request.url.queryParameter("after") == null
                val answer = SyncAnswer(5, full, 0, "", Preferences(), emptyList(), listOf(CardList(INBOX, name = "Inbox")), emptyList(), emptyList(), user)
                return MockResponse(body = json.encodeToString(answer))
            }
        }
        server.start()
        db = Room.inMemoryDatabaseBuilder(ApplicationProvider.getApplicationContext(), AppDatabase::class.java).build()
        repository = Repository(db.dao(), scope) { Api(OkHttpClient(), server.url("/")) }
    }

    @After
    fun stop() {
        scope.cancel()
        db.close()
        server.close()
    }

    private fun sync() = runBlocking { repository.sync() }

    private fun waitWithACard() {
        broken = true
        repository.perform(CreateCard(-1, INBOX, "Private"))
        assertEquals(SyncResult.Offline, sync())
        assertEquals(1, repository.data.value.queue.size)
        broken = false
    }

    @Test
    fun changesNeverGoOutForAnotherPerson() {
        sync()
        waitWithACard()
        user = anna
        assertEquals(SyncResult.Done, sync())
        assertEquals(emptyList<String>(), changes)
        val data = repository.data.value
        assertEquals(anna to emptyList<Pending>(), data.shown.user to data.queue)
        assertTrue(data.shown.cards.isEmpty())
        runBlocking { repository.flush() }
        assertEquals(emptyList<OpRow>(), runBlocking { db.dao().ops() })
    }

    @Test
    fun theFirstPersonKeepsTheDataOfAnOldServer() {
        user = null
        sync()
        waitWithACard()
        user = User(1, "Owner", "owner")
        sync()
        assertEquals(listOf("1 /api/cards"), changes)
    }

    @Test
    fun anotherPersonGetsNothingOfAnOldServer() {
        user = null
        sync()
        waitWithACard()
        user = anna
        sync()
        assertEquals(emptyList<String>(), changes)
    }

    private val state = AppState(
        revision = 1,
        user = User(1, "Owner", "owner"),
        people = listOf(Person(1, "Owner", "owner"), Person(2, "Anna", "anna")),
        teams = listOf(Team(5, "Band")),
        members = listOf(BoardPeople(10, listOf(1, 2))),
        boards = listOf(Board(10, "Songs", Tone.Blue, teamId = 5, role = Role.Editor), Board(11, "Read", Tone.Blue, teamId = 6, role = Role.Viewer)),
        lists = listOf(CardList(INBOX, name = "Inbox", cardIds = listOf(1)), CardList(20, 10, "Open"), CardList(21, 11, "Open")),
        labels = listOf(Label(1, "Loud", Tone.Red), Label(2, "Loud", Tone.Red, 5), Label(3, "Quiet", Tone.Blue)),
        cards = mapOf(1L to Card(1, INBOX, "Song", labels = listOf(Label(1, "Loud", Tone.Red), Label(3, "Quiet", Tone.Blue)))),
    )

    @Test
    fun cardsGetTheLabelsOfTheirTeam() {
        val moved = reduce(state, MoveCard(1, 20, null))
        assertEquals(listOf(2L), moved.cards[1]!!.labels.map { it.id })
        val given = reduce(moved, UpdateCard(1, CardPatch(assigneeIds = listOf(2, 1))))
        assertEquals(listOf("Owner", "Anna"), given.cards[1]!!.assignees.map { it.name })
        val back = reduce(given, MoveCard(1, INBOX, null)).cards[1]!!
        assertEquals(listOf(1L) to listOf("Owner"), back.labels.map { it.id } to back.assignees.map { it.name })
    }

    @Test
    fun rolesDecide() {
        assertTrue(state.can(null, Role.Admin) && state.can(10, Role.Editor))
        assertFalse(state.can(10, Role.Admin) || state.can(11, Role.Commenter) || state.can(99, Role.Commenter))
        assertEquals(listOf(2L), state.labelsFor(10).map { it.id })
        assertTrue(state.canMakeLabels(10))
        assertFalse(state.canMakeLabels(11))
        val comment = reduce(state, CreateComment(-1, 1, "Hi", "")).cards[1]!!
        assertTrue(comment.watching && state.isMine(comment.discussion[0]))
        assertFalse(state.isMine(Comment(2, "Hi", createdAt = "", author = Person(2, "Anna"))))
    }

    @Test
    fun linksAreCardsOrPeople() {
        val found = LINKS.findAll("@anna sees #12, not a@b.c or @@x").map { it.groupValues.drop(1) }.toList()
        assertEquals(listOf(listOf("", "anna"), listOf("12", "")), found)
    }
}
