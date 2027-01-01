package dev.cofob.cfbrello.data

import java.io.File
import java.io.IOException
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.serialization.KSerializer
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.encodeToJsonElement
import kotlinx.serialization.serializer
import okhttp3.Call
import okhttp3.Callback
import okhttp3.HttpUrl
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.MediaType.Companion.toMediaTypeOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import okio.BufferedSink
import okio.source

/** @property status 0 without an answer of the server. */
class ApiException(val status: Int, message: String) : IOException(message) {
    /** The same request can work later. */
    val isTemporary get() = status == 0 || status == 408 || status == 429 || status >= 500
}

suspend fun Call.await(): Response = suspendCancellableCoroutine { continuation ->
    continuation.invokeOnCancellation { cancel() }
    enqueue(
        object : Callback {
            override fun onFailure(call: Call, e: IOException) {
                if (!continuation.isCancelled) continuation.resumeWithException(ApiException(0, "No connection to the server"))
            }

            override fun onResponse(call: Call, response: Response) = continuation.resume(response) { _, value, _ -> value.close() }
        },
    )
}

private val JSON = "application/json".toMediaType()

/** The REST API of one server. The client adds the token. */
class Api(val http: OkHttpClient, val server: HttpUrl) {
    fun url(path: String): HttpUrl = requireNotNull(server.resolve("/api$path"))

    suspend inline fun <reified T> get(path: String): T = request(serializer<T>(), "GET", path)

    suspend inline fun <reified T> post(path: String, body: JsonObject, key: String? = null): T =
        request(serializer<T>(), "POST", path, body, key)

    suspend inline fun <reified B, reified T> send(method: String, path: String, body: B): T =
        request(serializer<T>(), method, path, json.encodeToJsonElement(serializer<B>(), body).jsonObject)

    suspend fun delete(path: String) = request(serializer<Unit>(), "DELETE", path)

    suspend fun <T> request(type: KSerializer<T>, method: String, path: String, body: JsonObject? = null, key: String? = null): T {
        val content = body?.toString()?.toRequestBody(JSON) ?: if (method == "GET" || method == "DELETE") null else "{}".toRequestBody(JSON)
        return answer(type, Request.Builder().url(url(path)).method(method, content), key)
    }

    suspend fun <T> upload(type: KSerializer<T>, path: String, name: String, file: File, mime: String, key: String?, onProgress: (Float) -> Unit): T {
        val url = url(path).newBuilder().addQueryParameter("name", name).build()
        val body = object : RequestBody() {
            override fun contentType() = mime.toMediaTypeOrNull()

            override fun contentLength() = file.length()

            override fun writeTo(sink: BufferedSink) {
                file.source().use { source ->
                    var sent = 0L
                    while (true) {
                        val count = source.read(sink.buffer, CHUNK)
                        if (count < 0) break
                        sink.emitCompleteSegments()
                        sent += count
                        onProgress(sent.toFloat() / contentLength())
                    }
                }
            }
        }
        return answer(type, Request.Builder().url(url).post(body), key)
    }

    private suspend fun <T> answer(type: KSerializer<T>, request: Request.Builder, key: String?): T {
        key?.let { request.header("Idempotency-Key", it) }
        return http.newCall(request.build()).await().use { response ->
            val text = withContext(Dispatchers.IO) {
                try {
                    response.body.string()
                } catch (_: IOException) {
                    throw ApiException(0, "The connection to the server broke")
                }
            }
            if (!response.isSuccessful) throw ApiException(response.code, errorText(text) ?: "The server answered with status ${response.code}")
            @Suppress("UNCHECKED_CAST")
            if (type.descriptor == serializer<Unit>().descriptor) return@use Unit as T
            withContext(Dispatchers.Default) {
                try {
                    json.decodeFromString(type, text)
                } catch (_: SerializationException) {
                    // Some networks answer all requests with a sign-in page.
                    throw ApiException(0, "This is not an answer of cfbrello")
                }
            }
        }
    }

    private companion object {
        const val CHUNK = 64 * 1024L
    }
}

internal fun errorText(text: String): String? = try {
    val fields = json.parseToJsonElement(text).jsonObject
    (fields["error_description"] ?: fields["error"])?.jsonPrimitive?.content
} catch (_: IllegalArgumentException) {
    null
}

@Serializable
private data class Created(val id: Long)

private fun place(vararg fields: Pair<String, Long?>) =
    JsonObject(fields.associate { (name, id) -> name to (id?.let { JsonPrimitive(it) } ?: JsonNull) })

/**
 * Sends a change and returns the ID of the new thing. The server knows [key], so a second try creates nothing twice.
 *
 * @param base the newest state of the server.
 */
internal suspend fun Api.send(op: Op, key: String, base: AppState): Long? {
    suspend fun create(path: String, body: JsonObject) = post<Created>(path, body, key).id
    suspend fun patch(path: String, body: JsonObject) = request(serializer<Unit>(), "PATCH", path, body)
    fun text(name: String, value: String) = buildJsonObject { put(name, JsonPrimitive(value)) }
    fun label(name: String, color: Tone, team: Long? = null) = buildJsonObject {
        put("name", JsonPrimitive(name))
        team?.let { put("team_id", JsonPrimitive(it)) }
        put("color", json.encodeToJsonElement(serializer<Tone>(), color))
    }
    when (op) {
        is CreateBoard -> return create("/boards", label(op.name, op.color, op.teamId))
        is UpdateBoard -> send<_, Unit>("PATCH", "/boards/${op.id}", op.patch)
        is CreateList -> return create("/boards/${op.boardId}/lists", text("name", op.name))
        is UpdateList -> send<_, Unit>("PATCH", "/lists/${op.id}", op.patch)
        is MoveList -> post<Unit>("/lists/${op.id}/move", place("before" to op.before))
        is CreateCard -> return create(
            "/cards",
            buildJsonObject {
                put("list_id", JsonPrimitive(op.listId))
                put("title", JsonPrimitive(op.title))
                put("top", JsonPrimitive(op.top))
                if (op.description.isNotEmpty()) put("description", JsonPrimitive(op.description))
                op.due?.let { put("due", JsonPrimitive(it)) }
                if (op.labelIds.isNotEmpty()) put("label_ids", json.encodeToJsonElement(serializer<List<Long>>(), op.labelIds))
            },
        )
        is UpdateCard -> send<_, Unit>("PATCH", "/cards/${op.id}", op.patch)
        is MoveCard -> post<Unit>("/cards/${op.id}/move", place("list_id" to op.listId, "before" to op.before))
        is WatchCard -> request(serializer<Unit>(), "PUT", "/cards/${op.id}/watch", buildJsonObject { put("on", JsonPrimitive(op.on)) })
        is CreateChecklist -> return create(
            "/cards/${op.cardId}/checklists",
            JsonObject(text("name", op.name) + ("items" to json.parseToJsonElement("[]"))),
        )
        is EditChecklist -> return sendChecklist(op, base)
        is DeleteChecklist -> delete("/checklists/${op.id}")
        is CheckItem -> patch("/items/${op.id}", buildJsonObject { put("done", JsonPrimitive(op.done)) })
        is CreateComment -> return create("/cards/${op.cardId}/comments", json.encodeToJsonElement(NewComment(op.body, op.withFiles)).jsonObject)
        is UpdateComment -> patch("/comments/${op.id}", text("body", op.body))
        is DeleteComment -> delete("/comments/${op.id}")
        is UploadFile -> error("Uploads have their own queue")
        is DeleteFile -> delete("/attachments/${op.id}")
        is CreateLabel -> return create("/labels", label(op.name, op.color, op.teamId))
        is UpdateLabel -> send<_, Unit>("PUT", "/labels/${op.id}", json.parseToJsonElement(label(op.name, op.color).toString()).jsonObject)
        is DeleteLabel -> delete("/labels/${op.id}")
        is SetPreferences -> send<_, Unit>("PUT", "/preferences", op.applyTo(base.preferences))
    }
    return null
}

internal fun AppState.checklist(op: EditChecklist) = cards[op.cardId]?.checklists?.find { it.id == op.id }

private suspend fun Api.sendChecklist(op: EditChecklist, base: AppState): Long? {
    val old = base.checklist(op) ?: throw ApiException(404, "Not found")
    val new = op.edit.applyTo(old)
    val body = new.copy(items = new.items.map { if ((it.id ?: 0) < 0) it.copy(id = null) else it })
    val answer = send<Checklist, Checklist>("PUT", "/cards/${op.cardId}/checklists/${op.id}", body)
    if (op.edit !is ChecklistEdit.Add) return null
    val known = old.items.mapTo(HashSet()) { it.id }
    return answer.items.last { it.id !in known }.id
}

@Serializable
private data class NewComment(val body: String, val withFiles: Boolean)
