package dev.cofob.cfbrello.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import dev.cofob.cfbrello.R
import dev.cofob.cfbrello.data.Board
import dev.cofob.cfbrello.data.BoardPatch
import dev.cofob.cfbrello.data.CreateBoard
import dev.cofob.cfbrello.data.CreateList
import dev.cofob.cfbrello.data.Tone
import dev.cofob.cfbrello.data.temporaryId
import dev.cofob.design.CfButton
import dev.cofob.design.CfButtonVariant
import dev.cofob.design.CfCheckbox
import dev.cofob.design.CfDialog
import dev.cofob.design.CfOption
import dev.cofob.design.CfSelect
import dev.cofob.design.CfSize
import dev.cofob.design.CfTextField
import dev.cofob.design.CfTypography
import dev.cofob.design.CofobTheme
import dev.cofob.design.cfHueColors

/** Text that looks like the text around it and saves itself when the person leaves it. */
@Composable
fun EditableText(text: String, onSave: (String) -> Unit, label: String, style: TextStyle, modifier: Modifier = Modifier, canBeEmpty: Boolean = false, enabled: Boolean = true) {
    if (!enabled) return Text(text, modifier, style = style)
    val state = rememberTextFieldState(text)
    val focus = LocalFocusManager.current
    var editing by remember { mutableStateOf(false) }
    val current by rememberUpdatedState(text)
    val save by rememberUpdatedState(onSave)
    fun finish() {
        editing = false
        val next = state.text.trim().replace(Regex("\\s+"), " ")
        if (next == current) return
        if (next.isEmpty() && !canBeEmpty) state.setTextAndPlaceCursorAtEnd(current) else save(next)
    }
    LaunchedEffect(text, editing) { if (!editing && state.text.toString() != text) state.setTextAndPlaceCursorAtEnd(text) }
    DisposableEffect(Unit) { onDispose { if (editing) finish() } }
    BasicTextField(
        state,
        modifier.onFocusChanged { if (it.isFocused) editing = true else if (editing) finish() }.semantics { contentDescription = label },
        textStyle = style,
        keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
        onKeyboardAction = { focus.clearFocus() },
        lineLimits = TextFieldLineLimits.MultiLine(),
        cursorBrush = SolidColor(CofobTheme.colors.accent),
    )
}

/** A button that becomes a field. It stays open, so that people can add several things. */
@Composable
fun AddText(label: String, placeholder: String, modifier: Modifier = Modifier, onAdd: (String) -> Unit) {
    var open by remember { mutableStateOf(false) }
    AnimatedContent(open, modifier, label = label) { isOpen ->
        if (!isOpen) {
            // The parent can be wider than the button.
            CfButton({ open = true }, Modifier.wrapContentWidth(Alignment.Start), CfButtonVariant.Ghost, CfSize.Sm, leading = { Glyph(R.drawable.ic_plus, 16.dp) }) { Text(label) }
            return@AnimatedContent
        }
        val state = rememberTextFieldState()
        val requester = remember { FocusRequester() }
        fun add() {
            val text = state.text.trim().toString()
            if (text.isEmpty()) return
            onAdd(text)
            state.clearText()
        }
        LaunchedEffect(Unit) { requester.requestFocus() }
        Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(CofobTheme.metrics.space1)) {
            CfTextField(
                state,
                Modifier.fillMaxWidth().focusRequester(requester),
                placeholder = placeholder,
                size = CfSize.Sm,
                keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
                onKeyboardAction = { if (state.text.isBlank()) open = false else add() },
            )
            Row(horizontalArrangement = Arrangement.spacedBy(CofobTheme.metrics.space1)) {
                CfButton({ add() }, size = CfSize.Sm) { Text("Add") }
                CfButton({ open = false }, variant = CfButtonVariant.Ghost, size = CfSize.Sm) { Text("Close") }
            }
        }
    }
}

@Composable
fun ColorPicker(selected: Tone?, onSelect: (Tone) -> Unit, modifier: Modifier = Modifier) {
    FlowRow(modifier.selectableGroup(), Arrangement.spacedBy(CofobTheme.metrics.space1)) {
        Tone.entries.forEach { tone ->
            val color = cfHueColors(tone.hue).solid
            Row(
                Modifier
                    .size(44.dp)
                    .selectable(tone == selected, onClick = { onSelect(tone) })
                    .semantics { contentDescription = tone.name }
                    .padding(6.dp)
                    .border(2.dp, if (tone == selected) color else Color.Transparent, CircleShape)
                    .padding(5.dp)
                    .background(color, CircleShape),
                verticalAlignment = Alignment.CenterVertically,
            ) {}
        }
    }
}

/** A dialog for one name, for example of a list. */
@Composable
fun NameDialog(title: String, value: String, onDismiss: () -> Unit, onSave: (String) -> Unit) {
    val state = rememberTextFieldState(value)
    val requester = remember { FocusRequester() }
    fun save() {
        val name = state.text.trim().toString()
        if (name.isEmpty()) return
        if (name != value) onSave(name)
        onDismiss()
    }
    LaunchedEffect(Unit) { requester.requestFocus() }
    CfDialog(onDismiss, title, size = CfSize.Sm, footer = {
        CfButton(onDismiss, variant = CfButtonVariant.Secondary) { Text("Cancel") }
        CfButton({ save() }) { Text("Save") }
    }) {
        CfTextField(
            state,
            Modifier.fillMaxWidth().focusRequester(requester),
            label = "Name",
            maxLength = 500,
            keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
            onKeyboardAction = { save() },
        )
    }
}

/** Makes a new board, or changes the name of an existing one. */
@Composable
fun BoardDialog(board: Board?, team: Long? = null, onDismiss: () -> Unit) {
    val model = LocalModel.current
    val teams = LocalState.current.teams
    if (board != null) return NameDialog("Rename the board", board.name, onDismiss) { model.update(board, BoardPatch(name = it)) }
    val state = rememberTextFieldState()
    var color by remember { mutableStateOf(Tone.Blue) }
    var withLists by remember { mutableStateOf(true) }
    /** 0 is a board for only this person. */
    var place by remember { mutableStateOf(team ?: 0L) }
    val requester = remember { FocusRequester() }
    fun create() {
        val name = state.text.trim().toString()
        if (name.isEmpty()) return
        val id = temporaryId()
        model.perform(CreateBoard(id, name, color, place.takeIf { it != 0L }))
        if (withLists) listOf("Today", "This week", "Later").forEach { model.perform(CreateList(temporaryId(), id, it)) }
        model.nav.board = id
        onDismiss()
    }
    LaunchedEffect(Unit) { requester.requestFocus() }
    CfDialog(onDismiss, "New board", size = CfSize.Sm, footer = {
        CfButton(onDismiss, variant = CfButtonVariant.Secondary) { Text("Cancel") }
        CfButton({ create() }) { Text("Create") }
    }) {
        Column(verticalArrangement = Arrangement.spacedBy(CofobTheme.metrics.space4)) {
            CfTextField(
                state,
                Modifier.fillMaxWidth().focusRequester(requester),
                label = "Name",
                maxLength = 500,
                keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
                onKeyboardAction = { create() },
            )
            if (teams.isNotEmpty()) {
                CfSelect(
                    listOf(CfOption(0L, "Only you")) + teams.map { CfOption(it.id, "The team ${it.name}") },
                    place,
                    { place = it },
                    Modifier.fillMaxWidth(),
                    label = "Who sees it",
                )
            }
            Text("Color", style = CfTypography.textSm)
            ColorPicker(color, { color = it })
            CfCheckbox(withLists, { withLists = it }, "Add the lists Today, This week, and Later")
        }
    }
}
