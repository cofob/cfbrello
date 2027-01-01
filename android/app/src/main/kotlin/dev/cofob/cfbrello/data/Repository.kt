package dev.cofob.cfbrello.data

import java.io.File
import java.util.UUID
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.serializer

/** A change in the queue. */
data class Pending(
    val seq: Long,
    val key: String,
    val op: Op,
    val born: String? = null,
    val error: String? = null,
    val otherText: String? = null,
    /** The server can have it already, so it must not change anymore. */
    val sent: Boolean = false,
) {
    val isReady get() = error == null && otherText == null
}

/** The state of the server, the changes that it does not have, and both together. */
data class Data(
    val loaded: Boolean = false,
    val base: AppState = AppState(),
    val queue: List<Pending> = emptyList(),
    val aliases: Map<Long, Long> = emptyMap(),
    val shown: AppState = AppState(),
) {
    /** The same data with the appearance of only this device. */
    fun withAppearance(own: Preferences?) = if (own == null) this else copy(shown = shown.copy(preferences = own))

    /** Computes [shown] again. */
    fun refreshed() = copy(shown = queue.filter { it.error == null }.fold(base) { state, it -> reduce(state, it.op) }.counted())
}

enum class SyncResult { Done, Offline, SignedOut }

/**
 * The data of the app. Changes show at once and wait in a queue for the server.
 *
 * There is no way back for a change: if the server refuses it, it leaves the queue, and [Data.shown] is made again.
 */
class Repository(private val dao: AppDao, private val scope: CoroutineScope, private val api: () -> Api?) {
    private val mutable = MutableStateFlow(Data())
    val data: StateFlow<Data> = mutable.asStateFlow()

    /** How much of each upload the server has. */
    private val mutableProgress = MutableStateFlow(emptyMap<Long, Float>())
    val progress: StateFlow<Map<Long, Float>> = mutableProgress.asStateFlow()

    private val lock = Any()
    private val writes = Channel<suspend () -> Unit>(Channel.UNLIMITED)
    private val syncing = Mutex()
    private val uploading = Mutex()

    /** Errors of the server for the first change in the queue. */
    private var failures = 0
    private val loading = CompletableDeferred<Unit>()

    init {
        scope.launch(Dispatchers.IO) {
            load()
            loading.complete(Unit)
            for (write in writes) write()
        }
    }

    suspend fun awaitLoaded() = loading.await()

    private suspend fun load() {
        val saved = dao.text(STATE)?.let { json.decodeFromString<AppState>(it) } ?: AppState()
        val cards = dao.cards().associate { it.id to json.decodeFromString<Card>(it.json) }
        val queue = dao.ops().map { Pending(it.seq, it.key, json.decodeFromString(it.json), it.born, it.error, it.otherText) }
        val aliases = dao.aliases().associate { it.temporary to it.real }
        synchronized(lock) {
            // A change can be faster than the database.
            val early = mutable.value.queue
            val next = (queue.maxOfOrNull { it.seq } ?: 0) + 1
            val all = queue + early.mapIndexed { index, it -> it.copy(seq = next + index) }
            mutable.value = Data(true, saved.copy(cards = cards), all, aliases).refreshed()
            if (early.isNotEmpty()) writes.trySend { dao.saveOps(all.drop(queue.size).map(::row)) }
        }
    }

    /** Changes the data at once and stores the difference soon after it. */
    private fun change(alias: Pair<Long, Long>? = null, edit: (Data) -> Data) = synchronized(lock) {
        val old = mutable.value
        val new = edit(old)
        if (new === old) return@synchronized
        mutable.value = new
        if (old.loaded) writes.trySend { store(old, new, alias) }
    }

    private suspend fun store(old: Data, new: Data, alias: Pair<Long, Long>?) {
        val changed = new.base.cards.filter { (id, card) -> old.base.cards[id] !== card }
        val meta = new.base.copy(cards = emptyMap())
        val before = old.queue.associateBy { it.seq }
        val seqs = new.queue.mapTo(HashSet()) { it.seq }
        dao.change(
            if (meta == old.base.copy(cards = emptyMap())) null else TextRow(STATE, json.encodeToString(meta)),
            changed.map { (id, card) -> CardRow(id, json.encodeToString(card)) },
            (old.base.cards.keys - new.base.cards.keys).toList(),
            new.queue.filter { before[it.seq] != it }.map(::row),
            before.keys.filter { it !in seqs },
            alias?.let { AliasRow(it.first, it.second) },
        )
    }

    private fun row(it: Pending) = OpRow(it.seq, it.key, json.encodeToString(serializer<Op>(), it.op), it.born, it.error, it.otherText)

    /** The ID on the server, if it is known. */
    fun resolve(id: Long): Long = data.value.aliases[id] ?: id

    /** Shows a change and puts it into the queue. */
    fun perform(change: Op) = change { old ->
        val op = old.aliases.entries.fold(change) { op, (old, new) -> op.withId(old, new) }
        val lost = if (op is DeleteComment) old.uploadsFor(op.id) else emptyList()
        lost.forEach { File((it.op as UploadFile).path).delete() }
        val data = if (lost.isEmpty()) old else old.copy(queue = old.queue - lost.toSet())
        val last = data.queue.lastOrNull()?.takeIf { it.isReady && !it.sent }
        val merged = last?.let { merge(it.op, op) }
        if (merged != null) {
            data.copy(queue = data.queue.dropLast(1) + last.copy(op = merged)).refreshed()
        } else {
            val born = op.card?.takeIf { it > 0 }?.let { data.shown.cards[it]?.createdAt }
            val pending = Pending((data.queue.maxOfOrNull { it.seq } ?: 0) + 1, UUID.randomUUID().toString(), op, born)
            data.copy(queue = data.queue + pending, shown = reduce(data.shown, op).counted())
        }
    }

    /** Typing makes many changes of one thing, and the server needs only the last one. */
    private fun merge(old: Op, new: Op): Op? = when {
        old is UpdateCard && new is UpdateCard && old.id == new.id && old.restored == null && new.restored == null ->
            old.copy(patch = old.patch + new.patch, oldDescription = old.oldDescription ?: new.oldDescription)
        old is SetPreferences && new is SetPreferences -> SetPreferences(JsonObject(old.fields + new.fields))
        else -> null
    }

    /** Takes a refused change or an upload out of the queue. */
    fun discard(seq: Long) = change { data ->
        val gone = data.queue.find { it.seq == seq } ?: return@change data
        // Files for a comment or a card that never comes have no place either.
        val lost = gone.op.creates?.let { data.uploadsFor(it) }.orEmpty() + gone
        lost.forEach { pending -> (pending.op as? UploadFile)?.let { File(it.path).delete() } }
        data.copy(queue = data.queue - lost.toSet()).refreshed()
    }

    fun retry(seq: Long) = edit(seq) { it.copy(error = null) }

    /** After a conflict of a description: keeps the own text, or the one of the server. */
    fun resolveText(seq: Long, keepOwn: Boolean) = change { data ->
        val pending = data.queue.find { it.seq == seq } ?: return@change data
        val op = pending.op as? UpdateCard ?: return@change data
        val new = if (keepOwn) op.copy(oldDescription = pending.otherText) else op.copy(patch = op.patch.copy(description = null), oldDescription = null)
        val queue = data.queue.map { if (it.seq == seq) it.copy(op = new, otherText = null) else it }
        data.copy(queue = queue.filter { (it.op as? UpdateCard)?.patch != CardPatch() }).refreshed()
    }

    private fun edit(seq: Long, edit: (Pending) -> Pending) =
        change { data -> data.copy(queue = data.queue.map { if (it.seq == seq) edit(it) else it }).refreshed() }

    /** Gets the changes of the server and sends the own ones. */
    suspend fun sync(): SyncResult {
        awaitLoaded()
        val api = api() ?: return SyncResult.SignedOut
        return try {
            syncing.withLock {
                pull(api)
                if (push(api)) pull(api)
            }
            SyncResult.Done
        } catch (error: ApiException) {
            if (error.status == 401) SyncResult.SignedOut else SyncResult.Offline
        }
    }

    private suspend fun pull(api: Api) {
        val after = data.value.base.revision
        val answer = api.get<SyncAnswer>(if (after == null) "/sync" else "/sync?after=$after")
        val new = withContext(Dispatchers.Default) { data.value.base.apply(answer) }
            // A list that comes back from the archive has cards that did not change.
            ?: api.get<SyncAnswer>("/sync").let { AppState().apply(it) }
            ?: throw ApiException(0, "The state of the server is not complete")
        // Changes of another person must not go out with the name of this one. The time of one person was that of the first one.
        val before = data.value.base
        val other = before.revision != null && answer.user != null && answer.user.id != (before.user?.id ?: FIRST_PERSON)
        if (other) return restart(new.takeIf { answer.full } ?: AppState().apply(api.get<SyncAnswer>("/sync")))
        // The cards on this device are from the app before version 0.5.0, which did not know people and files of comments.
        if (before.revision != null && before.user == null && answer.user != null && !answer.full) {
            val all = AppState().apply(api.get<SyncAnswer>("/sync")) ?: throw ApiException(0, "The state of the server is not complete")
            return change { it.copy(base = all).refreshed() }
        }
        change { it.copy(base = new).refreshed() }
    }

    /** Forgets everything of the person who was here before. */
    private fun restart(state: AppState?) {
        data.value.queue.forEach { pending -> (pending.op as? UploadFile)?.let { File(it.path).delete() } }
        change { Data(loaded = true, base = state ?: throw ApiException(0, "The state of the server is not complete")).refreshed() }
    }

    /** Sends the queue in its order. Returns whether the server got something. */
    private suspend fun push(api: Api): Boolean {
        var pushed = false
        val later = HashSet<Long>()
        while (true) {
            val next = data.value.queue.find { it.isReady && it.op !is UploadFile && it.seq !in later } ?: return pushed
            when (val check = check(next)) {
                Check.Later -> later += next.seq
                is Check.Refused -> edit(next.seq) { it.copy(error = check.reason) }
                is Check.Conflict -> edit(next.seq) { it.copy(otherText = check.text) }
                Check.Ready -> {
                    push(api, next)
                    pushed = true
                }
            }
        }
    }

    private sealed interface Check {
        data object Ready : Check
        data object Later : Check
        data class Refused(val reason: String) : Check
        data class Conflict(val text: String) : Check
    }

    private fun check(pending: Pending): Check {
        val (base, queue) = data.value.let { it.base to it.queue }
        val op = pending.op
        val missing = op.needs.filter { it < 0 }
        if (missing.isNotEmpty()) {
            // An upload or a refused change can still create it.
            return if (missing.all { id -> queue.any { it.op.creates == id } }) Check.Later else Check.Refused(GONE)
        }
        val card = op.card?.let(base.cards::get)
        if (card != null && pending.born != null && card.createdAt != pending.born) return Check.Refused(GONE)
        if (op is UpdateCard && op.patch.description != null && op.oldDescription != null && card != null) {
            val text = card.description
            if (text != op.oldDescription && text != op.patch.description) return Check.Conflict(text)
        }
        return Check.Ready
    }

    private suspend fun push(api: Api, pending: Pending) {
        var op = pending.op
        val base = data.value.base
        var created: Long? = null
        if (op is EditChecklist && op.edit is ChecklistEdit.Add) {
            val items = base.checklist(op)?.items.orEmpty()
            val known = op.known
            val text = op.edit.text
            if (known == null) op = op.copy(known = items.mapNotNull { it.id })
            // The answer to the first try got lost.
            else created = items.find { it.id !in known && it.text == text }?.id
        }
        edit(pending.seq) { it.copy(op = op, sent = true) }
        try {
            if (created == null) created = api.send(op, pending.key, base)
            failures = 0
        } catch (error: ApiException) {
            edit(pending.seq) { it.copy(sent = false) }
            val isGone = error.status == 404 && op.isDelete
            when {
                isGone -> Unit
                error.status == 401 -> throw error
                // One change that always fails must not stop the others.
                error.isTemporary && (error.status == 0 || ++failures < MAX_FAILURES) -> throw error
                else -> {
                    failures = 0
                    edit(pending.seq) { it.copy(error = if (error.status == 404) GONE else error.message) }
                    return
                }
            }
        }
        finish(pending.seq, op, created)
    }

    /** The server has the change, so it belongs to its state now. */
    private fun finish(seq: Long, op: Op, created: Long?) {
        val alias = op.creates?.let { old -> created?.let { old to it } }
        change(alias) { data ->
            val queue = data.queue.filter { it.seq != seq }
            val done = if (alias == null) op else op.created(alias.second)
            data.copy(
                // After a lost answer, the state of the server can have the new thing already.
                base = if (alias != null && data.base.has(done)) data.base else reduce(data.base, done),
                queue = if (alias == null) queue else queue.map { it.copy(op = it.op.withId(alias.first, alias.second)) },
                aliases = if (alias == null) data.aliases else data.aliases + alias,
            ).refreshed()
        }
    }

    /** Uploads have their own queue, because a large file must not stop the other changes. */
    suspend fun upload(): SyncResult {
        awaitLoaded()
        val api = api() ?: return SyncResult.SignedOut
        uploading.withLock {
            while (true) {
                val next = data.value.queue.find { it.isReady && it.op is UploadFile && it.op.needs.all { id -> id > 0 } } ?: return SyncResult.Done
                val op = next.op as UploadFile
                try {
                    val file = api.upload(serializer<Attachment>(), if (op.commentId == null) "/cards/${op.cardId}/attachments" else "/comments/${op.commentId}/attachments", op.name, File(op.path), op.mime, next.key) { part ->
                        mutableProgress.update { it + (op.id to part) }
                    }
                    change(op.id to file.id) { data ->
                        val card = data.base.cards[op.cardId]
                        val cards = if (card == null || card.files.any { it.id == file.id }) data.base.cards else data.base.cards + (card.id to card.copy(files = listOf(file) + card.files))
                        val queue = data.queue.filter { it.seq != next.seq }.map { it.copy(op = it.op.withId(op.id, file.id)) }
                        data.copy(base = data.base.copy(cards = cards), queue = queue, aliases = data.aliases + (op.id to file.id)).refreshed()
                    }
                    File(op.path).delete()
                } catch (error: ApiException) {
                    if (error.status == 401) return SyncResult.SignedOut
                    if (error.isTemporary) return SyncResult.Offline
                    edit(next.seq) { it.copy(error = if (error.status == 404) GONE else error.message) }
                } finally {
                    mutableProgress.update { it - op.id }
                }
            }
        }
    }

    /** Removes everything, also from the database. */
    suspend fun clear() {
        awaitLoaded()
        syncing.withLock {
            data.value.queue.forEach { pending -> (pending.op as? UploadFile)?.let { File(it.path).delete() } }
            change { Data(loaded = true) }
        }
    }

    /** Waits until the database has all changes. */
    suspend fun flush() {
        val done = CompletableDeferred<Unit>()
        writes.send { done.complete(Unit) }
        done.await()
    }

    private companion object {
        const val STATE = "state"
        const val FIRST_PERSON = 1L
        const val MAX_FAILURES = 5
        const val GONE = "It does not exist anymore"
    }
}

private fun Data.uploadsFor(id: Long) = queue.filter { it.op is UploadFile && id in it.op.needs }

private val Op.isDelete get() = this is DeleteChecklist || this is DeleteComment || this is DeleteFile || this is DeleteLabel

/** Whether the new thing of a change is there. */
private fun AppState.has(op: Op): Boolean = when (op) {
    is CreateBoard -> board(op.id) != null
    is CreateList -> list(op.id) != null
    is CreateCard -> op.id in cards
    is CreateChecklist -> cards[op.cardId]?.checklists?.any { it.id == op.id } == true
    is EditChecklist -> checklist(op)?.items?.any { it.id == op.creates } == true
    is CreateComment -> cards[op.cardId]?.discussion?.any { it.id == op.id } == true
    is CreateLabel -> labels.any { it.id == op.id }
    else -> false
}

private fun Op.created(id: Long): Op = when (this) {
    is CreateBoard -> copy(id = id)
    is CreateList -> copy(id = id)
    is CreateCard -> copy(id = id)
    is CreateChecklist -> copy(id = id)
    is CreateComment -> copy(id = id)
    is CreateLabel -> copy(id = id)
    is EditChecklist -> if (edit is ChecklistEdit.Add) copy(edit = edit.copy(item = id)) else this
    else -> this
}
