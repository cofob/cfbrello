package dev.cofob.cfbrello.ui

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.core.app.ApplicationProvider
import com.github.takahirom.roborazzi.captureScreenRoboImage
import dev.cofob.cfbrello.App
import dev.cofob.cfbrello.Dates
import dev.cofob.cfbrello.Due
import dev.cofob.cfbrello.data.BoardPatch
import dev.cofob.cfbrello.data.CardPatch
import dev.cofob.cfbrello.data.CheckItem
import dev.cofob.cfbrello.data.ChecklistEdit
import dev.cofob.cfbrello.data.CreateBoard
import dev.cofob.cfbrello.data.CreateCard
import dev.cofob.cfbrello.data.CreateChecklist
import dev.cofob.cfbrello.data.CreateComment
import dev.cofob.cfbrello.data.CreateLabel
import dev.cofob.cfbrello.data.CreateList
import dev.cofob.cfbrello.data.EditChecklist
import dev.cofob.cfbrello.data.INBOX
import dev.cofob.cfbrello.data.ListPatch
import dev.cofob.cfbrello.data.Look
import dev.cofob.cfbrello.data.Op
import dev.cofob.cfbrello.data.Tone
import dev.cofob.cfbrello.data.UpdateBoard
import dev.cofob.cfbrello.data.UpdateCard
import dev.cofob.cfbrello.data.UpdateList
import dev.cofob.design.CfColorMode
import java.time.LocalDate
import java.time.LocalTime
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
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
    val rule = createComposeRule()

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
            CreateCard(-36, INBOX, "Read about the weather"),
            CreateCard(-37, INBOX, "Renew the passport", due = Due(today.plusDays(9), null).toString()),
            CreateChecklist(-41, -31, "Compare"),
            EditChecklist(-31, -41, ChecklistEdit.Add(-51, "Weight")),
            EditChecklist(-31, -41, ChecklistEdit.Add(-52, "Price")),
            CheckItem(-31, -51, true),
            CreateComment(-61, -31, "The green one looks good.", "2026-12-01T10:00:00Z"),
        )
    }

    private fun show(mode: CfColorMode = CfColorMode.Light) {
        rule.setContent {
            val data by app.repository.data.collectAsState()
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
    fun dark() {
        show(CfColorMode.Dark)
        rule.onNodeWithText("Summer trip").performClick()
        picture("dark-board")
        rule.onNodeWithText("Buy a tent for two people").performClick()
        picture("dark-card")
    }

    @Test
    fun listsArchiveOldCards() {
        show()
        rule.onNodeWithText("Summer trip").performClick()
        rule.onNodeWithContentDescription("Actions for To do").performClick()
        rule.onNodeWithText("Automations").performClick()
        rule.onNodeWithText("Archive cards automatically").performClick()
        rule.onNodeWithText("Days in this list").assertExists()
        picture("list-rules")
        rule.onNodeWithText("Save").performClick()
        rule.waitForIdle()
        assertEquals(14, app.repository.data.value.shown.lists.first { it.name == "To do" }.archiveAfterDays)
    }

    @Test
    fun signIn() {
        rule.setContent { AppTheme(app.repository.data.value.shown.preferences, CfColorMode.Light) { SignIn(app.session, null) } }
        picture("sign-in")
    }
}
