package dev.cofob.cfbrello.data

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject
import kotlin.random.Random

/**
 * A change that a person made. It shows at once, and the server gets it when there is a connection.
 *
 * New things have a negative ID until the server answers. Then [withId] puts the real one into the changes that follow.
 */
@Serializable
sealed interface Op {
    fun withId(old: Long, new: Long): Op = this

    /** The new thing that this makes. */
    val creates: Long? get() = null

    /** What must exist on the server first. */
    val needs: List<Long> get() = emptyList()

    /** The card that must still be the same one, because the server can use the ID of a deleted card again. */
    val card: Long? get() = null
}

fun temporaryId(): Long = -Random.nextLong(1, 1L shl 52)

private fun Long.swap(old: Long, new: Long) = if (this == old) new else this

@Serializable @SerialName("board.create")
data class CreateBoard(val id: Long, val name: String, val color: Tone, val teamId: Long? = null) : Op {
    override val creates get() = id
}

@Serializable
data class BoardPatch(
    val name: String? = null,
    val color: Tone? = null,
    val starred: Boolean? = null,
    val archived: Boolean? = null,
    val style: Look? = null,
    val imageId: Long? = null,
    val dim: Int? = null,
)

@Serializable @SerialName("board.update")
data class UpdateBoard(val id: Long, val patch: BoardPatch) : Op {
    override fun withId(old: Long, new: Long) = copy(id = id.swap(old, new))
    override val needs get() = listOf(id)
}

@Serializable @SerialName("list.create")
data class CreateList(val id: Long, val boardId: Long, val name: String) : Op {
    override fun withId(old: Long, new: Long) = copy(boardId = boardId.swap(old, new))
    override val creates get() = id
    override val needs get() = listOf(boardId)
}

/** 0 removes the label or the time. */
@Serializable
data class ListPatch(
    val name: String? = null,
    val color: Tone? = null,
    val archived: Boolean? = null,
    val markCards: Mark? = null,
    val addLabelId: Long? = null,
    val collectsDone: Boolean? = null,
    val archiveAfterDays: Int? = null,
    val sortCards: Sort? = null,
    val takesDue: Takes? = null,
)

@Serializable @SerialName("list.update")
data class UpdateList(val id: Long, val patch: ListPatch) : Op {
    override fun withId(old: Long, new: Long) =
        copy(id = id.swap(old, new), patch = patch.copy(addLabelId = patch.addLabelId?.swap(old, new)))
    override val needs get() = listOfNotNull(id, patch.addLabelId)
}

@Serializable @SerialName("list.move")
data class MoveList(val id: Long, val before: Long?) : Op {
    override fun withId(old: Long, new: Long) = copy(id = id.swap(old, new), before = before?.swap(old, new))
    override val needs get() = listOfNotNull(id, before)
}

@Serializable @SerialName("card.create")
data class CreateCard(
    val id: Long,
    val listId: Long,
    val title: String,
    val description: String = "",
    val due: String? = null,
    val labelIds: List<Long> = emptyList(),
    val top: Boolean = false,
    val at: String = "",
) : Op {
    override fun withId(old: Long, new: Long) =
        copy(listId = listId.swap(old, new), labelIds = labelIds.map { it.swap(old, new) })
    override val creates get() = id
    override val needs get() = labelIds + listId
}

/** An empty [due] or [start] removes the date, and 0 removes the [cover]. */
@Serializable
data class CardPatch(
    val title: String? = null,
    val description: String? = null,
    val due: String? = null,
    val done: Boolean? = null,
    val archived: Boolean? = null,
    val labelIds: List<Long>? = null,
    val cover: Long? = null,
    val start: String? = null,
    val assigneeIds: List<Long>? = null,
) {
    /** One change after another one. */
    operator fun plus(next: CardPatch) = CardPatch(
        next.title ?: title,
        next.description ?: description,
        next.due ?: due,
        next.done ?: done,
        next.archived ?: archived,
        next.labelIds ?: labelIds,
        next.cover ?: cover,
        next.start ?: start,
        next.assigneeIds ?: assigneeIds,
    )
}

/**
 * @param oldDescription the text that the person started from. If the server has another one now, both must survive.
 * @param restored a card of the archive that comes back, because the state does not have it.
 */
@Serializable @SerialName("card.update")
data class UpdateCard(
    val id: Long,
    val patch: CardPatch,
    val oldDescription: String? = null,
    val restored: Card? = null,
) : Op {
    override fun withId(old: Long, new: Long) = copy(
        id = id.swap(old, new),
        patch = patch.copy(labelIds = patch.labelIds?.map { it.swap(old, new) }, cover = patch.cover?.swap(old, new)),
    )
    override val needs get() = listOfNotNull(id, patch.cover) + patch.labelIds.orEmpty()
    override val card get() = id
}

@Serializable @SerialName("card.move")
data class MoveCard(val id: Long, val listId: Long, val before: Long?) : Op {
    override fun withId(old: Long, new: Long) =
        copy(id = id.swap(old, new), listId = listId.swap(old, new), before = before?.swap(old, new))
    override val needs get() = listOfNotNull(id, listId, before)
    override val card get() = id
}

@Serializable @SerialName("card.watch")
data class WatchCard(val id: Long, val on: Boolean) : Op {
    override fun withId(old: Long, new: Long) = copy(id = id.swap(old, new))
    override val needs get() = listOf(id)
    override val card get() = id
}

@Serializable @SerialName("checklist.create")
data class CreateChecklist(val id: Long, val cardId: Long, val name: String) : Op {
    override fun withId(old: Long, new: Long) = copy(cardId = cardId.swap(old, new))
    override val creates get() = id
    override val needs get() = listOf(cardId)
    override val card get() = cardId
}

/** The server only takes a whole checklist, so this is one edit of the newest one. */
@Serializable
sealed interface ChecklistEdit {
    fun applyTo(list: Checklist): Checklist

    @Serializable @SerialName("rename")
    data class Rename(val name: String) : ChecklistEdit {
        override fun applyTo(list: Checklist) = list.copy(name = name)
    }

    @Serializable @SerialName("add")
    data class Add(val item: Long, val text: String) : ChecklistEdit {
        override fun applyTo(list: Checklist) = list.copy(items = list.items + ChecklistItem(item, text))
    }

    /** An empty text removes the item. */
    @Serializable @SerialName("text")
    data class Text(val item: Long, val text: String) : ChecklistEdit {
        override fun applyTo(list: Checklist) = list.copy(
            items = if (text.isEmpty()) list.items.filter { it.id != item }
            else list.items.map { if (it.id == item) it.copy(text = text) else it },
        )
    }
}

/** @param known the items on the server before the first try, to see after a lost answer whether the new one is there. */
@Serializable @SerialName("checklist.edit")
data class EditChecklist(val cardId: Long, val id: Long, val edit: ChecklistEdit, val known: List<Long>? = null) : Op {
    override fun withId(old: Long, new: Long) = copy(
        cardId = cardId.swap(old, new),
        id = id.swap(old, new),
        edit = if (edit is ChecklistEdit.Text) edit.copy(item = edit.item.swap(old, new)) else edit,
    )
    override val creates get() = (edit as? ChecklistEdit.Add)?.item
    override val needs get() = listOfNotNull(cardId, id, (edit as? ChecklistEdit.Text)?.item)
    override val card get() = cardId
}

@Serializable @SerialName("checklist.delete")
data class DeleteChecklist(val cardId: Long, val id: Long) : Op {
    override fun withId(old: Long, new: Long) = copy(cardId = cardId.swap(old, new), id = id.swap(old, new))
    override val needs get() = listOf(cardId, id)
    override val card get() = cardId
}

@Serializable @SerialName("item.check")
data class CheckItem(val cardId: Long, val id: Long, val done: Boolean) : Op {
    override fun withId(old: Long, new: Long) = copy(cardId = cardId.swap(old, new), id = id.swap(old, new))
    override val needs get() = listOf(cardId, id)
    override val card get() = cardId
}

/** @param withFiles uploads follow, so the text can be empty. */
@Serializable @SerialName("comment.create")
data class CreateComment(val id: Long, val cardId: Long, val body: String, val at: String, val withFiles: Boolean = false) : Op {
    override fun withId(old: Long, new: Long) = copy(cardId = cardId.swap(old, new))
    override val creates get() = id
    override val needs get() = listOf(cardId)
    override val card get() = cardId
}

@Serializable @SerialName("comment.update")
data class UpdateComment(val cardId: Long, val id: Long, val body: String, val at: String) : Op {
    override fun withId(old: Long, new: Long) = copy(cardId = cardId.swap(old, new), id = id.swap(old, new))
    override val needs get() = listOf(cardId, id)
    override val card get() = cardId
}

@Serializable @SerialName("comment.delete")
data class DeleteComment(val cardId: Long, val id: Long) : Op {
    override fun withId(old: Long, new: Long) = copy(cardId = cardId.swap(old, new), id = id.swap(old, new))
    override val needs get() = listOf(cardId, id)
    override val card get() = cardId
}

/**
 * @param commentId the comment that gets the file, or null for the card itself.
 * @param path the copy of the file in the storage of the app.
 */
@Serializable @SerialName("file.upload")
data class UploadFile(
    val id: Long,
    val cardId: Long,
    val name: String,
    val mime: String,
    val size: Long,
    val path: String,
    val commentId: Long? = null,
) : Op {
    override fun withId(old: Long, new: Long) = copy(cardId = cardId.swap(old, new), commentId = commentId?.swap(old, new))
    override val creates get() = id
    override val needs get() = listOfNotNull(cardId, commentId)
    override val card get() = cardId
}

@Serializable @SerialName("file.delete")
data class DeleteFile(val cardId: Long, val id: Long) : Op {
    override fun withId(old: Long, new: Long) = copy(cardId = cardId.swap(old, new), id = id.swap(old, new))
    override val needs get() = listOf(cardId, id)
    override val card get() = cardId
}

@Serializable @SerialName("label.create")
data class CreateLabel(val id: Long, val name: String, val color: Tone, val teamId: Long? = null) : Op {
    override val creates get() = id
}

@Serializable @SerialName("label.update")
data class UpdateLabel(val id: Long, val name: String, val color: Tone) : Op {
    override fun withId(old: Long, new: Long) = copy(id = id.swap(old, new))
    override val needs get() = listOf(id)
}

@Serializable @SerialName("label.delete")
data class DeleteLabel(val id: Long) : Op {
    override fun withId(old: Long, new: Long) = copy(id = id.swap(old, new))
    override val needs get() = listOf(id)
}

/** The fields that a person changed. The others can have newer values from another device. */
@Serializable @SerialName("preferences")
data class SetPreferences(val fields: JsonObject) : Op {
    fun applyTo(old: Preferences): Preferences {
        val all = json.encodeToJsonElement(Preferences.serializer(), old) as JsonObject
        return json.decodeFromJsonElement(Preferences.serializer(), JsonObject(all + fields))
    }
}
