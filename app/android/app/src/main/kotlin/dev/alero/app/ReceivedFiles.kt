package dev.alero.app

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import java.io.File

/** Files that arrived from a computer, for the app and for the service alike. */
internal object ReceivedFiles {
    fun displayName(c: Context, uri: Uri): String =
        (try { c.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { q -> if (q.moveToFirst()) q.getString(0) else null } } catch (_: Exception) { null })
            ?: uri.lastPathSegment ?: "archivo"

    /** How to open a received file, wherever it is now (Alero's folder or Descargas). Throws if it is gone. */
    fun view(c: Context, path: String, id: String): Intent {
        val fileLocations = c.getSharedPreferences("file_locations", Context.MODE_PRIVATE)
        val saved = fileLocations.getString("id:$id", null) ?: fileLocations.getString(path, null)
        var uri = saved?.let(Uri::parse)
        // Older versions moved received files without remembering their content URI.
        if (uri == null && !File(path).isFile && Build.VERSION.SDK_INT >= 29) {
            c.contentResolver.query(MediaStore.Downloads.EXTERNAL_CONTENT_URI,
                arrayOf(MediaStore.Downloads._ID),
                "${MediaStore.Downloads.RELATIVE_PATH} = ? AND ${MediaStore.Downloads.DISPLAY_NAME} = ?",
                arrayOf("Download/Alero/", File(path).name), "${MediaStore.Downloads.DATE_ADDED} DESC")?.use {
                if (it.moveToFirst()) uri = android.content.ContentUris.withAppendedId(MediaStore.Downloads.EXTERNAL_CONTENT_URI, it.getLong(0))
            }
        }
        if (uri == null) {
            val file = File(path)
            require(file.isFile && file.canRead()) { "missing file" }
            // Throws outside file_paths.xml's roots: Alero's private files are never copied out to be handed to others.
            uri = androidx.core.content.FileProvider.getUriForFile(c, "${c.packageName}.files", file)
        }
        if (uri?.scheme == "file") {
            val source = File(uri!!.path!!)
            val folder = File(c.cacheDir, "opened-files").apply { mkdirs() }
            val cached = File(folder, source.path.hashCode().toUInt().toString(16) + "-" + source.name)
            if (!cached.exists() || cached.length() != source.length() || cached.lastModified() != source.lastModified()) {
                val temporary = File.createTempFile("open-", ".part", folder)
                try {
                    source.copyTo(temporary, overwrite = true)
                    require(temporary.length() == source.length()) { "incomplete file" }
                    require(temporary.renameTo(cached)) { "cache publish failed" }
                    cached.setLastModified(source.lastModified())
                } finally { temporary.delete() }
            }
            uri = androidx.core.content.FileProvider.getUriForFile(c, "${c.packageName}.files", cached)
        }
        c.contentResolver.openAssetFileDescriptor(uri!!, "r")?.use {
            require(it.length != 0L) { "empty file" }
        } ?: error("unreadable file")
        val name = displayName(c, uri!!)
        val mime = FileOpening.mime(if (File(path).extension.equals("apk", true)) path else name,
            c.contentResolver.getType(uri!!), MimeTypeMap.getSingleton().getMimeTypeFromExtension(File(name).extension.lowercase()))
        return Intent(Intent.ACTION_VIEW).setDataAndType(uri, mime)
            .apply { clipData = ClipData.newRawUri("archivo", uri) }
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
    }
}
