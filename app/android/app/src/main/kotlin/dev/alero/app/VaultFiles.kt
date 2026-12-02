package dev.alero.app

import android.Manifest
import android.app.Activity
import android.content.ContentValues
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.media.MediaDataSource
import android.media.MediaPlayer
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.util.Size
import android.view.Gravity
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.MediaController
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileNotFoundException
import java.io.IOException

/** Files of the vault: brought in from the phone, taken out of it, and the originals that are then erased. */
internal object VaultFiles {
    private val ID = Regex("^[A-Za-z0-9_-]{24}$")
    private const val SPARE = 64L * 1024 * 1024

    /** Same folder as the records (VaultStore in vault.dart: the application support directory). */
    fun blob(c: Context, id: String): File {
        require(ID.matches(id)) { "bad id" }
        return File(File(c.filesDir, "secure-vault-v1").apply { mkdirs() }, "$id.avb")
    }

    /** The MediaStore entry behind what was picked (a photo, a video), if it is one. */
    private fun media(c: Context, uri: Uri): Uri? = when {
        Build.VERSION.SDK_INT < 29 -> null
        uri.authority == MediaStore.AUTHORITY -> uri
        else -> try { MediaStore.getMediaUri(c, uri) } catch (_: Exception) { null }
    }

    /**
     * The file's own bytes. Android blanks the place a photo was taken at unless asked not to, and the copy in the vault
     * is about to be the only one.
     */
    private fun source(c: Context, uri: Uri) = try {
        val m = media(c, uri)
        if (m != null && c.checkSelfPermission(Manifest.permission.ACCESS_MEDIA_LOCATION) == PackageManager.PERMISSION_GRANTED)
            c.contentResolver.openInputStream(MediaStore.setRequireOriginal(m)) else null
    } catch (_: Exception) { null } ?: c.contentResolver.openInputStream(uri) ?: throw FileNotFoundException("no stream")

    private fun declared(c: Context, uri: Uri): Long? = try {
        c.contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.SIZE), null, null, null)?.use {
            if (it.moveToFirst() && !it.isNull(0)) it.getLong(0) else null
        }
    } catch (_: Exception) { null }

    /** Encrypts what was picked. `whole`: every byte the system says it has was read, so it may stand for the original. */
    fun import(c: Context, uri: Uri, id: String): Map<String, Any> {
        val dest = blob(c, id)
        val says = declared(c, uri)
        if (dest.parentFile!!.usableSpace - (says ?: 0L) < SPARE) throw IOException("no space")
        val s = source(c, uri).use { VaultBlob.seal(it, dest) }
        return mapOf(
            "key" to s.key, "size" to s.size, "sha" to s.sha256,
            "mime" to (c.contentResolver.getType(uri) ?: ""), "thumb" to thumb(c, uri),
            "whole" to (s.size > 0 && says == s.size),
        )
    }

    private fun thumb(c: Context, uri: Uri): ByteArray = try {
        if (Build.VERSION.SDK_INT < 29) ByteArray(0)
        else ByteArrayOutputStream().also { c.contentResolver.loadThumbnail(uri, Size(256, 256), null).compress(Bitmap.CompressFormat.JPEG, 80, it) }.toByteArray()
    } catch (_: Exception) { ByteArray(0) }

    /** A plain copy in Downloads/Alero. */
    fun export(c: Context, id: String, key: ByteArray, name: String, mime: String) {
        val file = blob(c, id)
        if (Build.VERSION.SDK_INT < 29) {
            // No permission for Downloads there: the app's own folder on the shared storage, which a file manager shows.
            val dir = File(c.getExternalFilesDir(null) ?: throw IOException("no storage"), "Alero").apply { mkdirs() }
            // Never over another file.
            val dest = generateSequence(0) { it + 1 }.map { File(dir, if (it == 0) name else "$it-$name") }.first { !it.exists() }
            try { dest.outputStream().use { VaultBlob.open(file, key, it) } } catch (e: Exception) { dest.delete(); throw e }
            return
        }
        val r = c.contentResolver
        val v = ContentValues().apply {
            put(MediaStore.Downloads.DISPLAY_NAME, name)
            put(MediaStore.Downloads.MIME_TYPE, mime.ifEmpty { "application/octet-stream" })
            put(MediaStore.Downloads.RELATIVE_PATH, "Download/Alero")
            put(MediaStore.Downloads.IS_PENDING, 1)
        }
        val uri = r.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, v) ?: throw IOException("no entry")
        try {
            (r.openOutputStream(uri) ?: throw IOException("no stream")).use { VaultBlob.open(file, key, it) }
            r.update(uri, ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }, null, null)
        } catch (e: Exception) {
            r.delete(uri, null, null)
            throw e
        }
    }

    /** Providers of what is on this phone: erasing a cloud one's document would erase it in the cloud. */
    private val LOCAL = setOf("com.android.externalstorage.documents", "com.android.providers.media.documents", "com.android.providers.downloads.documents")

    /** Proof that it is still there. */
    private fun there(c: Context, uri: Uri): Boolean = try {
        c.contentResolver.openFileDescriptor(uri, "r").use { it != null }
    } catch (_: Exception) { false }

    /** An original that is still there, and its MediaStore entry when the system can be asked to erase it. */
    class Left(val id: String, val media: Uri?)

    /**
     * Erases the picked originals (entry id -> what was picked) with the permission the picker gave for each. For what it
     * does not cover there may be the system's own request, which the owner confirms (Android 11+).
     */
    fun erase(c: Context, originals: List<Pair<String, Uri>>): Pair<List<Left>, android.app.PendingIntent?> {
        val left = originals.mapNotNull { (id, u) ->
            if (u.authority !in LOCAL && u.authority != MediaStore.AUTHORITY) return@mapNotNull Left(id, null)
            // Asked of MediaStore before: afterwards there is nothing to ask about.
            val m = media(c, u)
            val erased = try { DocumentsContract.isDocumentUri(c, u) && DocumentsContract.deleteDocument(c.contentResolver, u) } catch (_: Exception) { false }
            // Erasing the document takes its permission along, so only MediaStore can still contradict the provider.
            if (erased && (m == null || !there(c, m))) null else Left(id, m)
        }
        val ask = left.mapNotNull { it.media }
        if (ask.isEmpty() || Build.VERSION.SDK_INT < 30) return left to null
        return left to (try { MediaStore.createDeleteRequest(c.contentResolver, ask) } catch (_: Exception) { null })
    }

    /** Once the owner allowed it: of the ones asked about, those still there, and those nobody could be asked about. */
    fun remaining(c: Context, left: List<Left>): List<String> = left.filter { it.media == null || there(c, it.media) }.map { it.id }

    /** What an import that was cut short left: without a record there is no key, so nobody can open it. */
    fun tidy(c: Context) {
        val old = System.currentTimeMillis() - 24 * 3600_000L
        File(c.filesDir, "secure-vault-v1").listFiles()?.forEach { f ->
            val orphan = f.name.endsWith(".avb") && !File(f.path.removeSuffix(".avb") + ".avlt").exists()
            if (f.lastModified() < old && (orphan || f.name.endsWith(".avb.partial"))) f.delete()
        }
    }

    /** The names of the new files on the disk too, not only their contents: the original goes next. */
    fun sync(c: Context) {
        val fd = android.system.Os.open(File(c.filesDir, "secure-vault-v1").path, android.system.OsConstants.O_RDONLY, 0)
        try { android.system.Os.fsync(fd) } finally { android.system.Os.close(fd) }
    }
}

/**
 * Plays a video of the vault, decrypted piece by piece in memory: nothing is written outside it. Not in the recent apps,
 * not in screenshots, and it closes when it leaves the screen.
 */
class VaultPlayer : Activity() {
    private var player: MediaPlayer? = null
    private var reader: VaultBlob.Reader? = null

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        val (file, key) = next ?: return finish()
        next = null
        window.setFlags(WindowManager.LayoutParams.FLAG_SECURE, WindowManager.LayoutParams.FLAG_SECURE)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        val r = try { VaultBlob.Reader(file, key) } catch (_: Exception) { setResult(FAILED); return finish() }
        reader = r
        val surface = SurfaceView(this)
        val root = FrameLayout(this).apply {
            setBackgroundColor(0xFF000000.toInt())
            addView(surface, FrameLayout.LayoutParams(-1, -1, Gravity.CENTER))
        }
        setContentView(root)
        val p = MediaPlayer()
        player = p
        val controls = MediaController(this).also { this.controls = it }
        controls.setMediaPlayer(object : MediaController.MediaPlayerControl {
            // The controls outlive the player for a moment: whatever they ask then has no answer.
            override fun start() = live(Unit) { p.start() }
            override fun pause() = live(Unit) { p.pause() }
            override fun getDuration() = live(0) { p.duration }
            override fun getCurrentPosition() = live(0) { p.currentPosition }
            override fun seekTo(ms: Int) = live(Unit) { p.seekTo(ms) }
            override fun isPlaying() = live(false) { p.isPlaying }
            override fun getBufferPercentage() = 0
            override fun canPause() = true
            override fun canSeekBackward() = true
            override fun canSeekForward() = true
            override fun getAudioSessionId() = 0
        })
        controls.setAnchorView(root)
        root.setOnClickListener { if (ready) controls.show() }
        // The picture keeps its shape, whatever the screen's.
        val fit = fit@{
            val (w, h) = p.videoWidth to p.videoHeight
            if (w == 0 || h == 0 || root.width == 0) return@fit
            val k = minOf(root.width / w.toFloat(), root.height / h.toFloat())
            surface.layoutParams = FrameLayout.LayoutParams((w * k).toInt(), (h * k).toInt(), Gravity.CENTER)
        }
        root.addOnLayoutChangeListener { v, l, t, rr, b, ol, ot, or, ob -> if (rr - l != or - ol || b - t != ob - ot) v.post(fit) }
        p.setOnPreparedListener {
            if (isFinishing || isDestroyed) return@setOnPreparedListener
            ready = true
            fit()
            it.start()
            controls.show()
        }
        p.setOnErrorListener { _, _, _ -> setResult(FAILED); finish(); true }
        try {
            p.setDataSource(object : MediaDataSource() {
                override fun readAt(position: Long, buffer: ByteArray, offset: Int, size: Int) = synchronized(r) {
                    try { r.readAt(position, buffer, offset, size) } catch (e: Exception) { throw IOException(e) }
                }
                override fun getSize() = r.size
                override fun close() = synchronized(r) { r.close() }
            })
            surface.holder.addCallback(object : SurfaceHolder.Callback {
                override fun surfaceCreated(h: SurfaceHolder) {
                    live(Unit) { p.setDisplay(h) }
                    if (!asked) { asked = true; p.prepareAsync() }
                }
                override fun surfaceChanged(h: SurfaceHolder, f: Int, w: Int, hh: Int) {}
                override fun surfaceDestroyed(h: SurfaceHolder) = live(Unit) { p.setDisplay(null) }
            })
        } catch (_: Exception) { setResult(FAILED); finish() }
    }

    private var ready = false
    private var asked = false
    private var controls: MediaController? = null

    private fun <T> live(none: T, f: () -> T): T = if (player == null) none else try { f() } catch (_: IllegalStateException) { none }

    /** Left for another app or the lock screen: the vault locks too (see the answer in MainActivity). */
    override fun onStop() {
        controls?.hide()
        super.onStop()
        if (!isFinishing) { setResult(LEFT); finish() }
    }

    override fun onDestroy() {
        controls?.hide()
        super.onDestroy()
        ready = false
        val p = player
        player = null
        p?.release()
        reader?.close()
    }

    companion object {
        const val LEFT = RESULT_FIRST_USER
        const val FAILED = RESULT_FIRST_USER + 1
        /** Not in the Intent: the system keeps those, and this is a key. */
        @Volatile internal var next: Pair<File, ByteArray>? = null
    }
}
