package dev.cofob.cfbrello.ui

import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.net.Uri
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import androidx.core.content.FileProvider
import dev.cofob.cfbrello.data.Api
import dev.cofob.cfbrello.data.ApiException
import dev.cofob.cfbrello.data.Attachment
import dev.cofob.cfbrello.data.Picture
import dev.cofob.cfbrello.data.UploadFile
import dev.cofob.cfbrello.data.await
import dev.cofob.cfbrello.data.temporaryId
import java.io.File
import java.io.IOException
import java.util.UUID
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.serializer
import okhttp3.Request

internal fun ContentResolver.nameOf(uri: Uri): String =
    query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) it.getString(0) else null }
        ?: uri.lastPathSegment?.substringAfterLast('/')
        ?: "file"

/**
 * Copies a file into the app, because the permission for its address ends before a late upload.
 *
 * Only `content:` addresses: a `file:` address of another app could name a private file of this one.
 */
suspend fun prepareUpload(context: Context, card: Long, uri: Uri, limit: Long, comment: Long? = null): UploadFile = withContext(Dispatchers.IO) {
    if (uri.scheme != ContentResolver.SCHEME_CONTENT || uri.authority.orEmpty().startsWith(context.packageName)) throw IOException("The file cannot be read")
    val resolver = context.contentResolver
    val name = resolver.nameOf(uri)
    val file = File(File(context.filesDir, "uploads").apply { mkdirs() }, UUID.randomUUID().toString())
    try {
        val input = resolver.openInputStream(uri) ?: throw IOException("The file cannot be read")
        input.use { source ->
            file.outputStream().use { target ->
                val buffer = ByteArray(64 * 1024)
                var size = 0L
                while (true) {
                    val count = source.read(buffer)
                    if (count < 0) break
                    size += count
                    if (limit in 1..<size) throw IOException("$name is larger than ${limit / 1024 / 1024} MB")
                    target.write(buffer, 0, count)
                }
            }
        }
        UploadFile(temporaryId(), card, name, resolver.getType(uri) ?: "application/octet-stream", file.length(), file.path, comment)
    } catch (error: SecurityException) {
        file.delete()
        throw IOException("The file cannot be read", error)
    } catch (error: IOException) {
        file.delete()
        throw error
    }
}

/** Makes a photo smaller, because the background of a screen needs no more than this. */
suspend fun uploadBackground(context: Context, api: Api, uri: Uri): Picture {
    val file = File(context.cacheDir, "${UUID.randomUUID()}.webp")
    try {
        withContext(Dispatchers.IO) {
            val bitmap = try {
                ImageDecoder.decodeBitmap(ImageDecoder.createSource(context.contentResolver, uri)) { decoder, info, _ ->
                    decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                    val scale = MAX_PICTURE / maxOf(info.size.width, info.size.height).toFloat()
                    if (scale < 1) decoder.setTargetSize((info.size.width * scale).toInt(), (info.size.height * scale).toInt())
                }
            } catch (_: IOException) {
                throw ApiException(400, "The image cannot be read")
            }
            file.outputStream().use { bitmap.compress(Bitmap.CompressFormat.WEBP_LOSSY, 85, it) }
        }
        val name = context.contentResolver.nameOf(uri).substringBeforeLast('.') + ".webp"
        return api.upload(serializer<Picture>(), "/images", name, file, "image/webp", null) {}
    } finally {
        file.delete()
    }
}

/** Loads a file and opens it in another app. */
suspend fun openFile(context: Context, api: Api, attachment: Attachment) {
    val name = attachment.name.replace('/', '_')
    val folder = File(context.cacheDir, "files/${attachment.id}")
    val file = File(folder, name)
    if (file.length() != attachment.size) {
        withContext(Dispatchers.IO) {
            folder.mkdirs()
            val url = api.url("/attachments/${attachment.id}/").newBuilder().addPathSegment(name).build()
            api.http.newCall(Request.Builder().url(url).build()).await().use { response ->
                if (!response.isSuccessful) throw ApiException(response.code, "The file cannot be loaded")
                try {
                    file.outputStream().use { response.body.byteStream().copyTo(it) }
                } catch (_: IOException) {
                    file.delete()
                    throw ApiException(0, "The connection to the server broke")
                }
            }
        }
    }
    val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
    val type = attachment.mime.ifEmpty { MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension) ?: "*/*" }
    val intent = Intent(Intent.ACTION_VIEW).setDataAndType(uri, type).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    context.startActivity(Intent.createChooser(intent, attachment.name))
}

private const val MAX_PICTURE = 2560
