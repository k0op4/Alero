package dev.alero.app

import android.app.DownloadManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.graphics.BitmapFactory
import android.graphics.drawable.Icon
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.SystemClock
import org.json.JSONObject

/**
 * Transfers in the notification shade, from the engine's own events: an incoming file waiting for consent
 * (Aceptar / Rechazar), live progress with Cancelar, and the result with a way to open it. Nothing is
 * accepted, downloaded or opened without the user's tap; the engine ignores a second answer.
 */
object TransferNotices {
    private const val CHANNEL = "transfers"
    private const val ALERT = "alerts" // Notifier's channel: an offer deserves a sound
    private const val RESULT = "results" // a finished file has its own (Cues), so its notice makes none
    private var ctx: Context? = null
    /** Not the main thread: the result's notice decodes a thumbnail. */
    private val worker by lazy { Handler(HandlerThread("alero-notices").apply { start() }.looper) }
    private class Shown(val b: TransferBatch) { var drawn = 0L; var closer: Runnable? = null }
    /** Batches still open, and the files waiting for consent (id -> its offer, when). Guarded by this object. */
    private val open = ArrayList<Shown>()
    private val offers = LinkedHashMap<String, Pair<JSONObject, Long>>()
    /** A receiver learns of the files one by one: how long an idle batch waits for another. */
    private const val GAP_MS = 1500L
    /** The cue does not wait that long: it would come well after the file is seen to be there. */
    private const val CUE_MS = 400L
    private const val OFFER_MS = 120_000L // the engine drops an unanswered offer after two minutes

    fun init(c: Context) {
        if (ctx != null) return
        ctx = c.applicationContext
        Notifier.init(c)
        Cues.init(c)
        nm(c).createNotificationChannel(
            NotificationChannel(RESULT, Tr.t("Archivos recibidos y fallos", "Received files and failures"), NotificationManager.IMPORTANCE_DEFAULT).apply {
                setSound(null, null)
                enableVibration(false)
            },
        )
        nm(c).createNotificationChannel(
            NotificationChannel(CHANNEL, Tr.t("Transferencias", "Transfers"), NotificationManager.IMPORTANCE_LOW).apply { setShowBadge(false) },
        )
    }

    fun nid(id: String) = 0x4000_0000 or (id.hashCode() and 0x0FFF_FFFF)

    private fun nm(c: Context) = c.getSystemService(NotificationManager::class.java)

    private fun notify(c: Context, id: Int, n: Notification) {
        try { nm(c).notify(id, n) } catch (_: SecurityException) { /* notifications denied: the app still shows it */ }
    }

    private fun act(c: Context, notice: Int, ids: Collection<String>, what: String, label: String): Notification.Action {
        val pi = PendingIntent.getBroadcast(
            c, (notice.toString() + what).hashCode(),
            Intent(c, TransferAction::class.java).putExtra(TransferAction.IDS, ids.toTypedArray())
                .putExtra(TransferAction.NOTICE, notice).putExtra(TransferAction.WHAT, what),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        return Notification.Action.Builder(null, label, pi).build()
    }

    /** Alero at a section (same path as the widgets: MainActivity.WIDGET). */
    private fun openApp(c: Context, section: String) = PendingIntent.getActivity(
        c, ("open-$section").hashCode(),
        Intent(c, MainActivity::class.java).putExtra(MainActivity.WIDGET, section)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    /** The file's type as a large icon (Fluent, like the rest of Alero); an image gets its own thumbnail via [thumb]. */
    private fun typeIcon(c: Context, name: String): Icon {
        val res = when (name.substringAfterLast('.', "").lowercase()) {
            "jpg", "jpeg", "png", "gif", "webp", "bmp", "heic", "avif" -> R.drawable.ic_n_image
            "mp4", "mkv", "mov", "webm", "avi", "mp3", "flac", "wav", "ogg", "m4a", "opus" -> R.drawable.ic_n_media
            else -> R.drawable.ic_n_file
        }
        return Icon.createWithResource(c, res)
    }

    /** A small thumbnail when the engine reports a readable image path; null otherwise (never throws). */
    private fun thumb(path: String): Icon? = try {
        val f = java.io.File(path)
        if (path.isEmpty() || !f.isFile) null else {
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeFile(path, bounds)
            val side = maxOf(bounds.outWidth, bounds.outHeight)
            if (side <= 0) null else {
                val o = BitmapFactory.Options().apply { inSampleSize = maxOf(1, side / 256) }
                BitmapFactory.decodeFile(path, o)?.let { Icon.createWithBitmap(it) }
            }
        }
    } catch (_: Throwable) { null }

    @Synchronized fun offer(e: JSONObject) {
        offers[e.getString("id")] = e to SystemClock.elapsedRealtime()
        drawOffers(e.optString("peer_id"))
    }

    private fun offerNid(peer: String) = nid("offer-$peer")

    /** One question per computer, however many files it wants to send. */
    private fun drawOffers(peer: String) {
        val c = ctx ?: return
        val now = SystemClock.elapsedRealtime()
        offers.values.removeAll { now - it.second > OFFER_MS }
        val mine = offers.filterValues { it.first.optString("peer_id") == peer }
        if (mine.isEmpty()) return nm(c).cancel(offerNid(peer))
        val e = mine.values.last().first
        val n = mine.size
        val who = e.optString("peer_name")
        val total = mine.values.sumOf { it.first.optLong("size") }
        val b = Notification.Builder(c, ALERT).setSmallIcon(R.drawable.ic_stat_alero)
            .setLargeIcon(typeIcon(c, e.optString("name")))
            .setSubText(who.ifEmpty { null })
            .setContentTitle(
                if (n == 1) Tr.t("${who.ifEmpty { "Un dispositivo" }} quiere enviarte un archivo", "${who.ifEmpty { "A device" }} wants to send you a file")
                else Tr.t("${who.ifEmpty { "Un dispositivo" }} quiere enviarte $n archivos", "${who.ifEmpty { "A device" }} wants to send you $n files"),
            )
            .setContentText("${mine.values.joinToString(", ") { it.first.optString("name") }} · ${WidgetText.size(total)}")
            .setContentIntent(openApp(c, "files"))
            .setAutoCancel(true)
            .setOnlyAlertOnce(true)
            .setTimeoutAfter(OFFER_MS)
            .addAction(act(c, offerNid(peer), mine.keys, TransferAction.DECLINE, Tr.t("Rechazar", "Decline")))
            .addAction(act(c, offerNid(peer), mine.keys, TransferAction.ACCEPT, if (n == 1) Tr.t("Aceptar descarga", "Accept download") else Tr.t("Aceptar todos", "Accept all")))
        notify(c, offerNid(peer), b.build())
    }

    private fun answered(id: String) {
        offers.remove(id)?.let { drawOffers(it.first.optString("peer_id")) }
    }

    /** A declined offer brings no further event. */
    @Synchronized fun declined(id: String) = answered(id)

    @Synchronized fun started(e: JSONObject) {
        val id = e.getString("id")
        answered(id)
        val peer = e.optString("peer_id")
        val incoming = e.optBoolean("incoming")
        val s = open.firstOrNull { it.b.peer == peer && it.b.incoming == incoming }
            ?: Shown(TransferBatch(peer, e.optString("peer_name"), incoming)).also { open.add(it) }
        s.closer?.let(worker::removeCallbacks)
        s.closer = null
        s.b.start(id, e.optString("name"), e.optLong("size"))
        // The first file shows at once; a hundred starting together are one redraw a second.
        draw(s, force = s.b.files.size == 1)
    }

    /** At most one redraw a second per batch: progress events come much faster. */
    @Synchronized fun progress(id: String, done: Long, total: Long) {
        val s = open.firstOrNull { id in it.b.files } ?: return
        s.b.files[id]?.let { it.done = done; if (total > 0) it.total = total }
        draw(s)
    }

    private fun draw(s: Shown, force: Boolean = false) {
        val c = ctx ?: return
        val now = SystemClock.elapsedRealtime()
        if (!force && now - s.drawn < 1000) return
        s.drawn = now
        val t = s.b
        val n = t.files.size
        val many = n > 1
        val name = t.files.values.first().name
        val total = t.bytes
        val b = Notification.Builder(c, CHANNEL).setSmallIcon(R.drawable.ic_stat_alero)
            .setLargeIcon(typeIcon(c, name))
            .setSubText(t.peerName.ifEmpty { null })
            .setContentTitle(
                if (many) (if (t.incoming) Tr.t("Recibiendo $n archivos", "Receiving $n files") else Tr.t("Enviando $n archivos", "Sending $n files"))
                else (if (t.incoming) Tr.t("Recibiendo ", "Receiving ") else Tr.t("Enviando ", "Sending ")) + name,
            )
            .setContentText(listOfNotNull(
                if (many) Tr.t("${t.over} de $n listos", "${t.over} of $n done") else null,
                if (total > 0) Tr.t("${WidgetText.size(t.bytesDone)} de ${WidgetText.size(total)}", "${WidgetText.size(t.bytesDone)} of ${WidgetText.size(total)}") else null,
            ).joinToString(" · ").ifEmpty { t.peerName })
            .setOngoing(true).setOnlyAlertOnce(true)
            .setContentIntent(openApp(c, "files"))
        if (t.running.isNotEmpty()) b.addAction(act(c, nid(t.first), t.running.keys, TransferAction.CANCEL, if (many) Tr.t("Cancelar todos", "Cancel all") else Tr.t("Cancelar", "Cancel")))
        // One file whose size is unknown has no progress; several still count one by one.
        val unknown = total <= 0 && !many
        if (Build.VERSION.SDK_INT >= 36) {
            // Live update card (like Quick Share): the system promotes it to the status bar chip and lock screen.
            b.setStyle(
                Notification.ProgressStyle().setStyledByProgress(false)
                    .setProgressSegments(listOf(Notification.ProgressStyle.Segment(1000)))
                    .setProgress(t.permille).setProgressIndeterminate(unknown),
            )
            // Extras, not the 36.1 setters: the project compiles against API 36, and older builds ignore the keys.
            b.addExtras(android.os.Bundle().apply {
                putBoolean("android.requestPromotedOngoing", true)
                if (!unknown) putCharSequence("android.shortCriticalText", "${t.permille / 10}%")
            })
        } else {
            b.setProgress(1000, t.permille, unknown)
        }
        notify(c, nid(t.first), b.build())
    }

    @Synchronized fun finished(e: JSONObject) {
        val id = e.getString("id")
        answered(id)
        val s = open.firstOrNull { id in it.b.files } ?: return
        s.b.end(id, e.optBoolean("ok"), e.optString("code") == "CANCELLED", e.optString("path"))
        s.b.files[id]?.hushed = Files.serves(id)
        if (s.b.running.isNotEmpty()) return draw(s)
        // All of them, as far as it is known: another one may start in a moment.
        draw(s, force = true)
        s.closer = Runnable { cue(s) }.also { worker.postDelayed(it, CUE_MS) }
    }

    @Synchronized private fun cue(s: Shown) {
        if (s.b.running.isNotEmpty()) return
        s.closer = Runnable { close(s) }.also { worker.postDelayed(it, GAP_MS - CUE_MS) }
        // Asked now: the order to attach it may come after the file.
        s.b.files.forEach { (id, f) -> if (ChatAttach.owns(id)) f.hushed = true }
        s.b.cue?.let(Cues::play)
    }

    @Synchronized private fun close(s: Shown) {
        val c = ctx ?: return
        if (s.b.running.isNotEmpty() || !open.remove(s)) return
        val t = s.b
        val id = nid(t.first)
        nm(c).cancel(id)
        // A chat's attachments have their own notice (the chat they go to).
        val ok = t.ok.filterKeys { !ChatAttach.owns(it) }
        val b = Notification.Builder(c, RESULT).setSmallIcon(R.drawable.ic_stat_alero).setAutoCancel(true)
            .setContentIntent(openApp(c, "files"))
        if (t.incoming && ok.isNotEmpty()) {
            val (one, f) = ok.entries.first().toPair()
            b.setLargeIcon(thumb(f.path) ?: typeIcon(c, f.name)).setSubText(t.peerName.ifEmpty { null })
            if (ok.size == 1 && t.failed == 0) {
                b.setContentTitle(Tr.t("Archivo recibido", "File received")).setContentText(f.name)
            } else {
                val of = ok.size + t.failed
                b.setContentTitle(
                    if (t.failed == 0) Tr.t("$of archivos recibidos", "$of files received")
                    else Tr.t("${ok.size} de $of archivos recibidos", "${ok.size} of $of files received"),
                ).setContentText(ok.values.joinToString(", ") { it.name })
                    .setStyle(Notification.InboxStyle().also { st -> ok.values.take(6).forEach { st.addLine(it.name) } })
            }
            // Share: the file goes on to a chat or app (the computer cannot attach it to one by itself).
            if (ok.size == 1) b.addAction(Notification.Action.Builder(null, Tr.t("Compartir", "Share"), PendingIntent.getActivity(
                c, ("share-$one").hashCode(),
                Intent(c, MainActivity::class.java).putExtra(MainActivity.SHARE_PATH, f.path).putExtra(MainActivity.SHARE_ID, one)
                    .putExtra(MainActivity.SHARE_TOKEN, MainActivity.shareToken(c))
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )).build())
            b.addAction(Notification.Action.Builder(null, Tr.t("Abrir en Alero", "Open in Alero"), openApp(c, "files")).build())
                .addAction(Notification.Action.Builder(null, Tr.t("Descargas", "Downloads"), PendingIntent.getActivity(
                    c, "downloads".hashCode(),
                    Intent(DownloadManager.ACTION_VIEW_DOWNLOADS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                    PendingIntent.FLAG_IMMUTABLE,
                )).build())
        } else if (t.failed > 0) {
            b.setContentTitle(Tr.t("No se completó la transferencia", "Transfer not completed")).setContentText(
                if (t.files.size == 1) t.files.values.first().name
                else Tr.t("Fallaron ${t.failed} de ${t.files.size} archivos", "${t.failed} of ${t.files.size} files failed"),
            )
        } else {
            return // sent (the progress notice just closed) or cancelled: no second notice
        }
        notify(c, id, b.build())
    }
}

/** Aceptar / Rechazar / Cancelar from a transfer notification, for every file it is about. */
class TransferAction : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        val ids = i.getStringArrayExtra(IDS) ?: return
        val what = i.getStringExtra(WHAT)
        // Close the offer first, so a second tap has nothing to press.
        if (what != CANCEL) c.getSystemService(NotificationManager::class.java).cancel(i.getIntExtra(NOTICE, 0))
        for (id in ids) try {
            when (what) {
                ACCEPT -> Bridge.respondTransfer(id, true)
                DECLINE -> { Bridge.respondTransfer(id, false); TransferNotices.declined(id) }
                CANCEL -> Bridge.cancelTransfer(id)
            }
        } catch (_: Throwable) {
            // engine not running: the offer or transfer is already gone
        }
    }

    companion object {
        const val IDS = "ids"
        const val NOTICE = "notice"
        const val WHAT = "what"
        const val ACCEPT = "accept"
        const val DECLINE = "decline"
        const val CANCEL = "cancel"
    }
}
