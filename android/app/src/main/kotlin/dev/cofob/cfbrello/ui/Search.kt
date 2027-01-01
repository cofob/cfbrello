package dev.cofob.cfbrello.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import dev.cofob.cfbrello.R
import dev.cofob.cfbrello.data.AppState
import dev.cofob.cfbrello.data.Card
import dev.cofob.cfbrello.data.CreateCard
import dev.cofob.cfbrello.data.INBOX
import dev.cofob.cfbrello.data.temporaryId
import dev.cofob.design.CfButton
import dev.cofob.design.CfButtonVariant
import dev.cofob.design.CfDialog
import dev.cofob.design.CfOption
import dev.cofob.design.CfSearchField
import dev.cofob.design.CfSelect
import dev.cofob.design.CfSize
import dev.cofob.design.CfTextField
import dev.cofob.design.CfTextarea
import dev.cofob.design.CfToastAction
import dev.cofob.design.CfTone
import dev.cofob.design.CofobTheme

/** A card and the text around the match, if the title does not have it. */
data class Hit(val card: Card, val note: String?)

private val WORD = Regex("[^\\p{L}\\p{N}]+")

/** Like the search of the server: each word is the start of a word in the title, the description, or the comments. */
fun search(state: AppState, query: String): List<Hit> {
    // A number means the card first.
    val number = query.trim().removePrefix("#").toLongOrNull()?.let(state.cards::get)
    val words = query.lowercase().split(WORD).filter { it.isNotEmpty() }
    if (words.isEmpty()) return emptyList()
    fun starts(text: String): Set<String> {
        val parts = text.lowercase().split(WORD)
        return words.filterTo(HashSet()) { word -> parts.any { it.startsWith(word) } }
    }
    return state.cards.values.mapNotNull { card ->
        val title = starts(card.title)
        val texts = listOf(card.description) + card.discussion.map { it.body }
        val found = texts.map { it to starts(it) }
        if (title.size + found.flatMapTo(HashSet()) { it.second }.count { it !in title } < words.size) return@mapNotNull null
        val text = found.find { (_, words) -> words.any { it !in title } }
        val note = text?.let { (text, words) ->
            val at = text.lowercase().indexOf(words.first { it !in title }).coerceAtLeast(0)
            text.substring((at - 30).coerceAtLeast(0), (at + 90).coerceAtMost(text.length)).replace('\n', ' ').trim()
        }
        Triple(title.size, card, note)
    }.sortedWith(compareByDescending<Triple<Int, Card, String?>> { it.first }.thenByDescending { it.second.updatedAt })
        .filter { it.second != number }.take(50).map { (_, card, note) -> Hit(card, note) }
        .let { hits -> if (number == null) hits else listOf(Hit(number, null)) + hits }
}

@Composable
fun Search() {
    val model = LocalModel.current
    val state = LocalState.current
    val metrics = CofobTheme.metrics
    val query = rememberTextFieldState()
    val requester = remember { FocusRequester() }
    val hits by remember(state.cards) { derivedStateOf { search(state, query.text.toString()) } }
    LaunchedEffect(Unit) { requester.requestFocus() }
    BackHandler { model.nav.search = false }
    Column(Modifier.fillMaxSize().background(CofobTheme.colors.canvas).statusBarsPadding().imePadding()) {
        Row(Modifier.padding(metrics.space2), verticalAlignment = Alignment.CenterVertically) {
            HeaderButton(R.drawable.ic_arrow_left, "Close") { model.nav.search = false }
            CfSearchField(query, Modifier.weight(1f).focusRequester(requester), placeholder = "Search all cards")
        }
        if (query.text.isNotBlank() && hits.isEmpty()) {
            Text("Nothing found", Modifier.fillMaxWidth().padding(metrics.space4), CofobTheme.colors.textMuted)
        }
        LazyColumn(contentPadding = PaddingValues(metrics.space4, metrics.space1, metrics.space4, metrics.space8), verticalArrangement = Arrangement.spacedBy(metrics.space2)) {
            items(hits, { it.card.id }) { hit ->
                PlannedCard(hit.card, {
                    model.nav.search = false
                    model.nav.card = hit.card.id
                }, listOfNotNull(state.placeOf(hit.card), hit.note).joinToString(" · "))
            }
        }
    }
}

/** Adds a card from anywhere. The last field is the list, which is the Inbox at first. */
@Composable
fun QuickAdd(draft: Draft) {
    val model = LocalModel.current
    val state = LocalState.current
    val title = rememberTextFieldState(draft.title)
    val description = rememberTextFieldState(draft.description)
    var list by remember { mutableStateOf(INBOX) }
    val requester = remember { FocusRequester() }
    val close = { model.nav.draft = null }
    fun add() {
        val name = title.text.trim().toString()
        if (name.isEmpty()) return
        val id = temporaryId()
        model.perform(CreateCard(id, list, name, description.text.toString(), at = now()))
        close()
        model.toasts.show("Card added", name, CfTone.Success, CfToastAction("Open") { model.nav.card = id })
    }
    LaunchedEffect(Unit) { requester.requestFocus() }
    CfDialog(close, "New card", size = CfSize.Sm, footer = {
        CfButton(close, variant = CfButtonVariant.Secondary) { Text("Cancel") }
        CfButton({ add() }) { Text("Add card") }
    }) {
        Column(verticalArrangement = Arrangement.spacedBy(CofobTheme.metrics.space4)) {
            CfTextField(
                title,
                Modifier.fillMaxWidth().focusRequester(requester),
                label = "Title",
                maxLength = 500,
                keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
                onKeyboardAction = { add() },
            )
            if (draft.description.isNotEmpty()) CfTextarea(description, Modifier.fillMaxWidth(), label = "Description", rows = 4)
            CfSelect(
                state.lists.filter(state::canEdit).map { item -> CfOption(item.id, listOfNotNull(item.boardId?.let(state::board)?.name, item.name).joinToString(" / ")) },
                list,
                { list = it },
                Modifier.fillMaxWidth(),
                label = "List",
            )
        }
    }
}
