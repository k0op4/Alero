package dev.alero.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Handler
import android.os.Looper
import org.json.JSONObject
import java.util.concurrent.Executors

/**
 * Files the computer sent for a conversation (`pb.x.chat.attach`, from Mensajes). Android lets no app put a file in
 * another app's chat by itself, so: if the chat's notification takes files in its answer, they go that way at once;
 * otherwise the chat opens with them ready to send, from a notice (or directly while Alero is on screen).
 */
object ChatAttach {
    private const val CHANNEL = "attach"
    private data class Target(val peer: String, val key: String, val pkg: String, val address: String, val title: String)
    private data class Ready(val id: String, val uri: Uri, val mime: String, val name: String)

    private var ctx: Context? = null
    private val main = Handler(Looper.getMainLooper())
    private val pool = Executors.newSingleThreadExecutor()
    /** Who is sending each incoming transfer, where the finished ones are, and the ones that belong to a chat. */
    private val senders = bounded<String>()
    private val paths = bounded<Pair<String, String>>()
    private val targets = bounded<Target>()
    private val ready = LinkedHashMap<Target, ArrayList<Ready>>()
    private val flushes = HashMap<Target, Runnable>()
    /** Files asked for a chat and not here yet: the ones that came first wait for them, to go together. */
    private val coming = HashMap<Target, HashSet<String>>()
    private var notices = 0

    private fun <V> bounded() = object : LinkedHashMap<String, V>() {
        override fun removeEldestEntry(e: MutableMap.MutableEntry<String, V>) = size > 200
    }

    fun init(c: Context) {
        ctx = c.applicationContext
        c.getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, Tr.t("Adjuntar en un chat", "Attach to a chat"), NotificationManager.IMPORTANCE_HIGH),
        )
    }

    @Synchronized fun owns(id: String) = id in targets

    @Synchronized fun started(e: JSONObject) {
        if (e.optBoolean("incoming")) senders[e.getString("id")] = e.optString("peer_id")
    }

    /** The order and the file travel apart: either can come first. */
    @Synchronized fun ask(peer: String, b: JSONObject) {
        val id = b.optString("id").take(64)
        if (id.isEmpty() || senders[id].let { it != null && it != peer }) return
        val t = Target(peer, b.optString("key"), b.optString("pkg"), b.optString("address"), b.optString("title").take(200))
        targets[id] = t
        coming.getOrPut(t) { HashSet() }.add(id)
        paths[id]?.let { arrived(id, it.first, it.second) }
    }

    @Synchronized fun finished(e: JSONObject) {
        val id = e.getString("id")
        val path = e.optString("path")
        if (!e.optBoolean("ok") || path.isEmpty() || id !in senders) {
            targets[id]?.let { gone(it, id) }
            return
        }
        val name = java.io.File(path).name
        paths[id] = path to name
        if (id in targets) arrived(id, path, name)
    }

    private fun arrived(id: String, path: String, name: String) {
        val t = targets[id] ?: return
        if (senders[id] != t.peer) return
        val c = ctx ?: return
        Thread {
            settled(c, path)
            val view = find(c, path, id)
            if (view == null) { result(t.peer, id, "failed"); gone(t, id) }
            else main.post { collect(t, Ready(id, view.data!!, view.type ?: "application/octet-stream", name)) }
        }.start()
    }

    /** The open app moves a received file to Descargas: handing it over half-way would leave the chat with a file that goes away. */
    private fun settled(c: Context, path: String) {
        Thread.sleep(500)
        val moved = c.getSharedPreferences("file_locations", Context.MODE_PRIVATE)
        val until = System.currentTimeMillis() + 60_000
        while (MainActivity.dart && java.io.File(path).isFile && moved.getString(path, null) == null && System.currentTimeMillis() < until) Thread.sleep(300)
    }

    private fun find(c: Context, path: String, id: String): Intent? = try { ReceivedFiles.view(c, path, id) } catch (_: Exception) { null }

    /** Several files for the same chat go together: in a moment, once none of them is still on its way. */
    @Synchronized private fun collect(t: Target, r: Ready) {
        ready.getOrPut(t) { ArrayList() }.add(r)
        gone(t, r.id)
    }

    @Synchronized private fun gone(t: Target, id: String) {
        coming[t]?.remove(id)
        flushes.remove(t)?.let(main::removeCallbacks)
        if (!coming[t].isNullOrEmpty()) return
        coming.remove(t)
        flushes[t] = Runnable {
            val files = synchronized(this) { flushes.remove(t); ready.remove(t) }
            if (files != null) pool.execute { deliver(t, files) }
        }.also { main.postDelayed(it, 800) }
    }

    private fun result(peer: String, id: String, how: String) =
        Bridge.sendTo(peer, "pb.x.chat.attach.result", JSONObject().put("id", id).put("how", how))

    private fun deliver(t: Target, files: List<Ready>) {
        val c = ctx ?: return
        val left = files.filterNot { f ->
            (t.key.isNotEmpty() && NotifListener.attach(t.key, f.uri, f.mime)).also { if (it) result(t.peer, f.id, "sent") }
        }
        if (left.isEmpty()) return
        val how = try {
            val send = intent(c, t, left)
            if (MainActivity.visible) { c.startActivity(send); "opened" } else { notice(c, t, left, send); "notice" }
        } catch (_: Exception) { "failed" }
        left.forEach { result(t.peer, it.id, how) }
    }

    /** The app's own "share" with the conversation already chosen (the share sheet's direct targets use the same id). */
    private fun intent(c: Context, t: Target, files: List<Ready>): Intent {
        val pkg = t.pkg.ifEmpty { android.provider.Telephony.Sms.getDefaultSmsPackage(c) ?: "" }
        val uris = ArrayList(files.map { it.uri })
        val i = Intent(if (uris.size == 1) Intent.ACTION_SEND else Intent.ACTION_SEND_MULTIPLE)
            .setType(sharedMime(files.map { it.mime }))
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
        if (uris.size == 1) i.putExtra(Intent.EXTRA_STREAM, uris[0]) else i.putParcelableArrayListExtra(Intent.EXTRA_STREAM, uris)
        i.clipData = ClipData.newRawUri("archivo", uris[0]).apply { uris.drop(1).forEach { addItem(ClipData.Item(it)) } }
        // Two deliveries are two shares: without it Android just brings the last one's screen back, with its old files.
        if (android.os.Build.VERSION.SDK_INT >= 29) i.identifier = java.util.UUID.randomUUID().toString()
        if (pkg.isNotEmpty()) i.setPackage(pkg)
        if (t.address.isNotEmpty()) i.putExtra("address", t.address)
        NotifListener.shortcut(t.key)?.let {
            i.putExtra("android.intent.extra.shortcut.ID", it) // Intent.EXTRA_SHORTCUT_ID
            if (pkg.startsWith("com.whatsapp") && '@' in it) i.putExtra("jid", it)
        }
        return i
    }

    private fun notice(c: Context, t: Target, files: List<Ready>, send: Intent) {
        val what = if (files.size == 1) files[0].name else Tr.t("${files.size} archivos", "${files.size} files")
        // One per delivery: a second one must not take the place of files not attached yet.
        val id = TransferNotices.nid("attach-${t.peer}-${t.key}-${t.address}-${notices++}")
        val n = Notification.Builder(c, CHANNEL).setSmallIcon(R.drawable.ic_stat_alero)
            .setContentTitle(Tr.t("Adjuntar en ${t.title}", "Attach to ${t.title}"))
            .setContentText(Tr.t("$what · toca para abrir el chat y enviarlo", "$what · tap to open the chat and send it"))
            .setAutoCancel(true)
            // A new one, not the last updated: that keeps the old files' permission and the chat could not read these.
            .setContentIntent(PendingIntent.getActivity(c, id, send, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_CANCEL_CURRENT))
            .build()
        c.getSystemService(NotificationManager::class.java).notify(id, n)
    }
}

/** One type for several files: the same, the same family, or anything. */
internal fun sharedMime(all: List<String>): String {
    val set = all.toSet()
    if (set.size == 1) return set.first()
    val family = set.map { it.substringBefore('/') }.toSet()
    return if (family.size == 1) "${family.first()}/*" else "*/*"
}
