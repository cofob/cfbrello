package dev.cofob.cfbrello.ui

import androidx.compose.ui.test.assertCountEquals
import dev.cofob.cfbrello.Account
import dev.cofob.cfbrello.data.BoardPeople
import dev.cofob.cfbrello.data.Comment
import dev.cofob.cfbrello.data.Member
import dev.cofob.cfbrello.data.Person
import dev.cofob.cfbrello.data.Role
import dev.cofob.cfbrello.data.Team
import dev.cofob.cfbrello.data.User
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import androidx.activity.ComponentActivity
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.TouchInjectionScope
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performFirstLinkClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import androidx.test.core.app.ApplicationProvider
import com.github.takahirom.roborazzi.captureScreenRoboImage
import dev.cofob.cfbrello.App
import dev.cofob.cfbrello.Dates
import dev.cofob.cfbrello.Due
import dev.cofob.cfbrello.Settings
import dev.cofob.cfbrello.data.AppState
import dev.cofob.cfbrello.data.Board
import dev.cofob.cfbrello.data.BoardPatch
import dev.cofob.cfbrello.data.Card
import dev.cofob.cfbrello.data.CardList
import dev.cofob.cfbrello.data.CardPatch
import dev.cofob.cfbrello.data.CheckItem
import dev.cofob.cfbrello.data.ChecklistEdit
import dev.cofob.cfbrello.data.Corners
import dev.cofob.cfbrello.data.CreateBoard
import dev.cofob.cfbrello.data.CreateCard
import dev.cofob.cfbrello.data.CreateChecklist
import dev.cofob.cfbrello.data.CreateComment
import dev.cofob.cfbrello.data.CreateLabel
import dev.cofob.cfbrello.data.CreateList
import dev.cofob.cfbrello.data.Data
import dev.cofob.cfbrello.data.Density
import dev.cofob.cfbrello.data.EditChecklist
import dev.cofob.cfbrello.data.INBOX
import dev.cofob.cfbrello.data.ListPatch
import dev.cofob.cfbrello.data.Look
import dev.cofob.cfbrello.data.Op
import dev.cofob.cfbrello.data.SetPreferences
import dev.cofob.cfbrello.data.Sort
import dev.cofob.cfbrello.data.Tone
import dev.cofob.cfbrello.data.UpdateBoard
import dev.cofob.cfbrello.data.UpdateCard
import dev.cofob.cfbrello.data.UpdateList
import dev.cofob.design.CfColorMode
import java.time.LocalDate
import java.time.LocalTime
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Opens each screen. With `-Pscreenshots=<folder>`, it also stores pictures. */
@RunWith(RobolectricTestRunner::class)
class ScreensTest {
    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private val app = ApplicationProvider.getApplicationContext<App>()
    private val today = LocalDate.now()

    private fun perform(vararg ops: Op) = ops.forEach(app.repository::perform)

    @Before
    fun fill() = runBlocking {
        app.repository.awaitLoaded()
        val (board, second) = -1L to -2L
        val (open, doing, done) = Triple(-11L, -12L, -13L)
        perform(
            CreateBoard(board, "Summer trip", Tone.Teal),
            CreateBoard(second, "Home", Tone.Orange),
            CreateBoard(-3, "Reading", Tone.Purple),
            UpdateBoard(second, BoardPatch(style = Look.Mesh, starred = true)),
            UpdateBoard(-3, BoardPatch(style = Look.Dots)),
            CreateList(open, board, "To do"),
            CreateList(doing, board, "Doing"),
            CreateList(done, board, "Done"),
            UpdateList(doing, ListPatch(color = Tone.Blue)),
            UpdateList(done, ListPatch(color = Tone.Green, collectsDone = true)),
            CreateLabel(-21, "Important", Tone.Red),
            CreateLabel(-22, "Shopping", Tone.Blue),
            CreateCard(-31, open, "Buy a tent for two people", "Must be **light**, and dry in the rain.\n\n- Under 2 kg\n- Two doors", Due(today.minusDays(1), null).toString(), listOf(-21, -22)),
            CreateCard(-32, open, "Print the map", due = Due(today, LocalTime.of(18, 30)).toString()),
            CreateCard(-33, open, "Ask Mira about the train"),
            CreateCard(-34, doing, "Find a place near the lake", due = Due(today.plusDays(4), null).toString()),
            CreateCard(-35, doing, "New shoes"),
            UpdateCard(-35, CardPatch(done = true)),
            CreateChecklist(-41, -31, "Compare"),
            EditChecklist(-31, -41, ChecklistEdit.Add(-51, "Weight")),
            EditChecklist(-31, -41, ChecklistEdit.Add(-52, "Price")),
            CheckItem(-31, -51, true),
            CreateComment(-61, -31, "The green one looks good.", "2026-12-01T10:00:00Z"),
        )
    }

    private fun show(mode: CfColorMode = CfColorMode.Light) {
        rule.setContent {
            val shared by app.repository.data.collectAsState()
            val settings by app.settings.values.collectAsState()
            val own = shared.withAppearance(settings.appearance)
            // Only the server makes the Inbox.
            val cards = listOf(Card(-36, INBOX, "Read about the weather"), Card(-37, INBOX, "Renew the passport", Due(today.plusDays(9), null).toString()))
            val data = own.copy(
                shown = own.shown.copy(
                    lists = listOf(CardList(INBOX, name = "Inbox", cardIds = cards.map { it.id })) + own.shown.lists,
                    cards = own.shown.cards + cards.associateBy { it.id },
                ),
            )
            AppTheme(data.shown.preferences, mode) {
                CompositionLocalProvider(LocalData provides data, LocalState provides data.shown, LocalDates provides Dates(data.shown.preferences, true)) {
                    Workspace(app)
                }
            }
        }
    }

    private fun picture(name: String) {
        rule.waitForIdle()
        val folder = System.getProperty("screenshots").orEmpty()
        if (folder.isNotEmpty()) captureScreenRoboImage("$folder/$name.png")
    }

    private fun tour(size: String) {
        rule.onNodeWithText("Home").assertExists()
        picture("$size-boards")
        rule.onNodeWithText("Summer trip").performClick()
        rule.onNodeWithText("Buy a tent for two people").assertExists()
        picture("$size-board")
        rule.onNodeWithText("Buy a tent for two people").performClick()
        rule.waitUntil(5000) { rule.onAllNodes(hasText("Description")).fetchSemanticsNodes().isNotEmpty() }
        picture("$size-card")
        rule.onNodeWithContentDescription("Close").performClick()
        rule.waitForIdle()
        rule.onAllNodesWithText("Inbox").onFirst().performClick()
        picture("$size-inbox")
        rule.onAllNodesWithText("Planner").onFirst().performClick()
        picture("$size-planner")
        rule.onAllNodesWithText("Settings").onFirst().performClick()
        picture("$size-settings")
        rule.onNodeWithText("Labels").performClick()
        rule.onNodeWithText("Important").assertExists()
        rule.onNodeWithContentDescription("New card").performClick()
        picture("$size-add")
        rule.onNodeWithText("Cancel").performClick()
        rule.onAllNodes(hasContentDescription("Search")).onFirst().performClick()
        picture("$size-search")
    }

    @Test
    fun outerScreen() {
        show()
        tour("outer")
    }

    @Test
    @Config(qualifiers = "w932dp-h704dp-420dpi")
    fun innerScreen() {
        show()
        tour("inner")
    }

    @Test
    @Config(qualifiers = "w932dp-h704dp-420dpi")
    fun theInboxCanHide() {
        show()
        rule.onNodeWithText("Summer trip").performClick()
        rule.onNodeWithText("Renew the passport").assertExists()
        picture("inner-with-inbox")
        rule.onNodeWithContentDescription("Hide the Inbox").performClick()
        rule.onNodeWithText("Renew the passport").assertDoesNotExist()
        picture("inner-without-inbox")
        rule.onNodeWithContentDescription("Show the Inbox").performClick()
        rule.onNodeWithText("Renew the passport").assertExists()
    }

    @Test
    @Config(qualifiers = "w932dp-h704dp-420dpi")
    fun theInboxMovesWhileACardOpensAndCloses() {
        show()
        rule.onNodeWithText("Summer trip").performClick()
        rule.waitForIdle()
        fun edge() = rule.onNodeWithText("To do").getUnclippedBoundsInRoot().left.value
        val open = edge()
        fun steps(action: () -> Unit): List<Float> {
            rule.mainClock.autoAdvance = false
            action()
            val places = List(12) {
                rule.mainClock.advanceTimeBy(48)
                edge()
            }
            rule.mainClock.autoAdvance = true
            rule.waitForIdle()
            return places
        }
        val closing = steps { rule.onNodeWithText("Ask Mira about the train").performClick() }
        val closed = edge()
        assertTrue("$open $closed", closed < open - 200)
        assertTrue("$closing", closing.count { it > closed + 5 && it < open - 5 } >= 3)
        val opening = steps { rule.onNodeWithContentDescription("Close").performClick() }
        assertEquals(open, edge(), 1f)
        assertTrue("$opening", opening.count { it > closed + 5 && it < open - 5 } >= 3)
    }

    @Test
    fun dark() {
        show(CfColorMode.Dark)
        rule.onNodeWithText("Summer trip").performClick()
        picture("dark-board")
        rule.onNodeWithText("Buy a tent for two people").performClick()
        picture("dark-card")
    }

    @Test
    @Config(qualifiers = "w932dp-h704dp-420dpi")
    fun theInboxMakesSpaceForItsCard() {
        show()
        rule.onNodeWithText("Summer trip").performClick()
        rule.waitForIdle()
        fun edge() = rule.onNodeWithText("To do").getUnclippedBoundsInRoot().left.value
        fun TouchInjectionScope.at(text: String) =
            rule.onNodeWithText(text).getUnclippedBoundsInRoot().let { Offset(it.left.toPx() + 20, it.top.toPx() + 10) }
        val before = edge()
        val root = rule.onRoot()
        val inbox = rule.onNodeWithText("Read about the weather").getUnclippedBoundsInRoot()
        root.performTouchInput {
            down(at("Renew the passport"))
            advanceEventTime(400)
            moveTo(at("Renew the passport"))
        }
        assertEquals(before, edge(), 1f)
        root.performTouchInput { moveTo(at("Print the map")) }
        rule.waitForIdle()
        assertTrue("$before ${edge()}", edge() < before - 100)
        picture("inner-drag-from-inbox")
        // Back at the Inbox, it has its full width again.
        root.performTouchInput { moveTo(Offset(110.dp.toPx(), inbox.top.toPx())) }
        rule.waitForIdle()
        assertEquals(before, edge(), 1f)
        root.performTouchInput { moveTo(at("Print the map")) }
        rule.waitForIdle()
        root.performTouchInput { cancel() }
        rule.waitForIdle()
        assertEquals(before, edge(), 1f)
    }

    private fun isOpen() = rule.onAllNodes(hasContentDescription("Close")).fetchSemanticsNodes().isNotEmpty()

    /** Moves a finger over the open card, from the place of a text. */
    private fun swipe(text: String, x: Float, y: Float, steps: Int = 12) {
        val start = rule.onNodeWithText(text).getUnclippedBoundsInRoot()
        rule.onRoot().performTouchInput {
            val from = Offset(start.left.toPx() + 30, start.top.toPx() + 10)
            down(from)
            repeat(steps) { step -> moveTo(from + Offset(x.dp.toPx(), y.dp.toPx()) * ((step + 1f) / steps), 16) }
            // The finger rests, so that only the distance counts.
            advanceEventTime(300)
            moveBy(Offset.Zero)
            up()
        }
        rule.waitForIdle()
    }

    @Test
    fun aSwipeDownClosesTheCardOnTheOuterScreen() {
        show()
        rule.onNodeWithText("Summer trip").performClick()
        rule.onNodeWithText("Buy a tent for two people").performClick()
        rule.waitForIdle()
        swipe("Description", 0f, 60f)
        assertTrue(isOpen())
        // A text that is not at its start only scrolls.
        swipe("Comments", 0f, -400f)
        swipe("Comments", 0f, 200f)
        assertTrue(isOpen())
        repeat(3) { if (isOpen()) swipe("Compare", 0f, 300f) }
        assertFalse(isOpen())
        rule.onNodeWithText("Print the map").assertExists()
        // The bar does not scroll, and it also closes the card.
        rule.onNodeWithText("Print the map").performClick()
        rule.waitForIdle()
        swipe("Summer trip / To do", 0f, 300f)
        assertFalse(isOpen())
    }

    @Test
    @Config(qualifiers = "w932dp-h704dp-420dpi")
    fun aSwipeToTheRightClosesTheCardOnTheInnerScreen() {
        show()
        rule.onNodeWithText("Summer trip").performClick()
        rule.onNodeWithText("Ask Mira about the train").performClick()
        rule.waitForIdle()
        swipe("Comments", 60f, 0f)
        swipe("Comments", -200f, 0f)
        swipe("Comments", 0f, 300f)
        assertTrue(isOpen())
        swipe("Comments", 260f, 0f)
        assertFalse(isOpen())
        rule.onNodeWithText("Print the map").performClick()
        rule.waitForIdle()
        assertTrue(isOpen())
    }

    @Test
    fun numbersOpenOtherCards() {
        val (map, tent) = 32L to 31L
        val state = AppState(
            revision = 1,
            boards = listOf(Board(1, "Trip", Tone.Teal)),
            lists = listOf(CardList(INBOX, name = "Inbox"), CardList(2, 1, "To do", cardIds = listOf(tent, map))),
            cards = listOf(Card(tent, 2, "Tent", description = "See #$map and #99, not `#$map`"), Card(map, 2, "Map", done = true)).associateBy { it.id },
        )
        assertEquals(listOf(map, tent), search(state, "#$map").map { it.card.id })
        rule.setContent {
            AppTheme(state.preferences, CfColorMode.Light) {
                CompositionLocalProvider(LocalData provides Data(true, state, shown = state), LocalState provides state, LocalDates provides Dates(state.preferences, true)) {
                    Workspace(app)
                }
            }
        }
        rule.onNodeWithText("Trip").performClick()
        rule.onNodeWithText("Tent").performClick()
        rule.waitForIdle()
        rule.onNodeWithText("See #32 Map and #99, not #32").performFirstLinkClick()
        rule.waitForIdle()
        rule.onNodeWithText("Mentioned in").assertExists()
        picture("outer-mentioned-in")
        // Back goes to the card with the link, and then to the board.
        rule.runOnIdle { rule.activity.onBackPressedDispatcher.onBackPressed() }
        rule.waitForIdle()
        rule.onNodeWithText("See #32 Map and #99, not #32").assertExists()
        rule.runOnIdle { rule.activity.onBackPressedDispatcher.onBackPressed() }
        rule.waitForIdle()
        assertFalse(isOpen())
    }

    @Test
    fun theDeviceCanHaveItsOwnAppearance() {
        fun shared() = app.repository.data.value.shown.preferences
        show()
        rule.onAllNodesWithText("Settings").onFirst().performClick()
        rule.onNodeWithText("Dense").performClick()
        rule.waitForIdle()
        assertEquals(Density.Dense, shared().density)
        rule.onNodeWithText("Same appearance on all devices").performClick()
        rule.onNodeWithText("Comfortable").performClick()
        rule.onNodeWithText("Round").performClick()
        rule.waitForIdle()
        // The server gets nothing of it, and the device keeps it after a new start.
        assertEquals(Density.Dense to Corners.Normal, shared().density to shared().corners)
        assertEquals(1, app.repository.data.value.queue.count { it.op is SetPreferences })
        val own = Settings(app).values.value.appearance!!
        assertEquals(Density.Comfortable to Corners.Round, own.density to own.corners)
        picture("outer-own-appearance")
        rule.onNodeWithText("Same appearance on all devices").performClick()
        rule.waitForIdle()
        assertEquals(null, Settings(app).values.value.appearance)
        assertEquals(Density.Dense, shared().density)
    }

    @Test
    fun listsArchiveOldCards() {
        show()
        rule.onNodeWithText("Summer trip").performClick()
        rule.onNodeWithContentDescription("Actions for To do").performClick()
        rule.onNodeWithText("Automations").performClick()
        rule.onNodeWithText("Archive cards automatically").performClick()
        rule.onNodeWithText("Days in this list").assertExists()
        rule.onNodeWithText("Take cards by their date").assertExists()
        picture("list-rules")
        rule.onNodeWithText("Save").performClick()
        rule.waitForIdle()
        assertEquals(14, app.repository.data.value.shown.lists.first { it.name == "To do" }.archiveAfterDays)
    }

    @Test
    fun boardsCanShowOnlySomeLabels() {
        show()
        rule.onNodeWithText("Summer trip").performClick()
        rule.onNodeWithContentDescription("Filter cards").performClick()
        // The first one is on the card of the board.
        rule.onAllNodesWithText("Shopping").onLast().performClick()
        picture("label-filter")
        rule.onNodeWithText("Done").performClick()
        rule.waitForIdle()
        rule.onNodeWithText("Buy a tent for two people").assertExists()
        rule.onNodeWithText("Print the map").assertDoesNotExist()
        rule.onNodeWithText("1/3").assertExists()
        picture("board-filtered")
        rule.onNodeWithContentDescription("Filter cards (1)").performClick()
        rule.onNodeWithText("Show all cards").performClick()
        rule.onNodeWithText("Done").performClick()
        rule.waitForIdle()
        rule.onNodeWithText("Print the map").assertExists()
    }

    @Test
    fun listsCanSortTheirCards() {
        show()
        rule.onNodeWithText("Summer trip").performClick()
        rule.onNodeWithContentDescription("Actions for To do").performClick()
        rule.onNodeWithText("Sort cards").performClick()
        picture("list-sort")
        rule.onNodeWithText("Oldest first").performClick()
        rule.waitForIdle()
        assertEquals(Sort.Oldest, app.repository.data.value.shown.lists.first { it.name == "To do" }.sortCards)
        rule.onNodeWithContentDescription("Sorted: Oldest first").assertExists()
    }

    /** A team with three people, of whom the first one looks at the screen. */
    private fun team(role: Role): AppState {
        val people = listOf(Person(1, "Mira Stone", "mira"), Person(2, "Anna Lind", "anna"), Person(3, "Boris K", "boris"))
        val comments = listOf(
            Comment(1, "Can you do it on Monday, @mira?", "@Anna Lind", "2026-12-01T10:00:00Z", author = people[1]),
            Comment(2, "Yes", "ui", "2026-12-01T11:00:00Z", author = people[0]),
        )
        return AppState(
            revision = 1,
            user = User(1, "Mira Stone", "mira", "mira@example.com", admin = true),
            people = people,
            teams = listOf(Team(5, "The Band", admin = true, members = people.map { Member(it.id, it.name, it.handle, it.id == 1L) })),
            members = listOf(BoardPeople(1, listOf(1, 2, 3))),
            unread = 2,
            boards = listOf(
                Board(1, "Album", Tone.Purple, teamId = 5, team = "The Band", role = role, public = true, cards = 2),
                Board(2, "Home", Tone.Orange),
                Board(3, "Film", Tone.Teal, teamId = 6, team = "Others", role = Role.Viewer),
            ),
            lists = listOf(CardList(INBOX, name = "Inbox"), CardList(2, 1, "To do", cardIds = listOf(31, 32))),
            cards = listOf(
                Card(31, 2, "Record the vocals", description = "With @anna", assignees = people.take(2), discussion = comments, watching = true),
                Card(32, 2, "Mix the drums", assignees = people.drop(2)),
            ).associateBy { it.id },
        )
    }

    private fun show(state: AppState) = rule.setContent {
        AppTheme(state.preferences, CfColorMode.Light) {
            CompositionLocalProvider(LocalData provides Data(true, state, shown = state), LocalState provides state, LocalDates provides Dates(state.preferences, true)) {
                Workspace(app)
            }
        }
    }

    @Test
    fun teamsHaveTheirBoardsAndPeople() {
        show(team(Role.Editor))
        rule.onNodeWithText("The Band").assertExists()
        rule.onNodeWithText("Shared with you").assertExists()
        picture("team-boards")
        rule.onNodeWithText("Album").performClick()
        rule.onNodeWithText("Add a card").assertExists()
        rule.onNodeWithContentDescription("Filter cards").performClick()
        rule.onNodeWithText("Boris K").performClick()
        rule.onNodeWithText("Done").performClick()
        rule.waitForIdle()
        rule.onNodeWithText("Record the vocals").assertDoesNotExist()
        rule.onNodeWithContentDescription("Filter cards (1)").performClick()
        rule.onNodeWithText("Show all cards").performClick()
        rule.onNodeWithText("Done").performClick()
        picture("team-board")
        rule.onNodeWithText("Record the vocals").performClick()
        rule.waitForIdle()
        picture("team-card")
        // Only the own comment can change.
        rule.onAllNodesWithText("Edit").assertCountEquals(1)
        rule.onAllNodesWithText("Delete").assertCountEquals(1)
        rule.onNodeWithText("People").performClick()
        rule.onNodeWithText("Mira Stone (you)").assertExists()
        picture("team-assignees")
    }

    @Test
    fun viewersOnlyRead() {
        show(team(Role.Viewer))
        rule.onNodeWithText("Album").performClick()
        rule.waitForIdle()
        for (text in listOf("Add a card", "Add a list")) rule.onNodeWithText(text).assertDoesNotExist()
        rule.onNodeWithContentDescription("Actions for To do").assertDoesNotExist()
        rule.onNodeWithText("Record the vocals").performClick()
        rule.waitForIdle()
        picture("team-viewer")
        for (text in listOf("Labels", "Due date", "Attach", "Edit", "Delete")) rule.onNodeWithText(text).assertDoesNotExist()
        rule.onNodeWithContentDescription("Archive").assertDoesNotExist()
        rule.onNodeWithContentDescription("New comment").assertDoesNotExist()
        rule.onNodeWithContentDescription("Stop the notifications about this card").assertExists()
    }

    @Test
    fun boardsCanBeShared() {
        val server = MockWebServer()
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest) = when (val path = request.url.encodedPath) {
                "/api/boards/1/access" -> MockResponse(
                    body = """{"team_role":"editor","public":{"key":"secret","files":true,"comments":false,"people":false,"history":false},"members":[
                        {"id":1,"name":"Mira Stone","handle":"mira","role":"admin","from_team":true,"guest":false},
                        {"id":2,"name":"Anna Lind","handle":"anna","role":"editor","from_team":true,"guest":false},
                        {"id":4,"name":"Zoe","handle":"zoe","role":"viewer","from_team":false,"guest":true}]}""",
                )
                "/api/notifications" -> MockResponse(
                    body = """{"unread":1,"more":false,"notifications":[{"id":1,"kind":"mentioned","actor":"@Anna Lind","card_id":31,"card":"Record the vocals",
                        "board_id":1,"board":"Album","text":"Can you do it on Monday, @mira?","created_at":"2026-12-01T10:00:00Z","read":false}]}""",
                )
                "/api/invitations" -> MockResponse(body = "[]")
                else -> MockResponse(404, body = """{"error":"$path"}""")
            }
        }
        server.start()
        app.session.use(Account(server.url("/"), "token"))
        fun wait(text: String) = rule.waitUntil(5000) { rule.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty() }
        show(team(Role.Admin))
        rule.onNodeWithContentDescription("Notifications (2)").performClick()
        wait("Anna Lind mentioned you in \"Record the vocals\"")
        picture("team-notifications")
        rule.onNodeWithText("Anna Lind mentioned you in \"Record the vocals\"").performClick()
        rule.waitForIdle()
        rule.onNodeWithContentDescription("New comment").assertExists()
        rule.onNodeWithContentDescription("Close").performClick()
        rule.waitForIdle()
        rule.onNodeWithContentDescription("Share (public)").performClick()
        wait("Zoe")
        picture("team-share")
        rule.onNodeWithText("Everybody with the link can read").assertExists()
        rule.onNodeWithText(server.url("/p/secret").toString()).assertExists()
        app.session.forget()
        server.close()
    }

    @Test
    fun signIn() {
        val preferences = app.repository.data.value.shown.preferences
        rule.setContent { AppTheme(preferences, CfColorMode.Light) { SignIn(app.session, null) } }
        picture("sign-in")
    }
}
