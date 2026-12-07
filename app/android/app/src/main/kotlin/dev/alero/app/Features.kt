package dev.alero.app

import android.app.WallpaperManager
import android.content.BroadcastReceiver
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.wifi.WifiInfo
import android.net.wifi.WifiManager
import android.os.BatteryManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.StatFs
import android.view.RoundedCorner
import android.view.WindowManager
import android.annotation.SuppressLint
import android.graphics.Bitmap
import android.graphics.drawable.Drawable
import android.graphics.BitmapFactory
import android.net.Uri
import android.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.File

/**
 * Phone side of the app messages (Protocol.md §6, `pb.x.*`). Runs in the foreground service, so it keeps
 * working without the UI. Each handler only uses public Android APIs; the special ones (notification access)
 * are granted by the user in system settings.
 */
/**
 * The other computer selecting Disconnect produces "paused_remote" locally:
 * that does NOT mean the Android owner asked Alero to stop listening. Keep the
 * normal reconnect grace period so Windows can reconnect without re-pairing.
 * Only a local intentional pause (or revoked trust) requests an immediate stop.
 */
internal fun stopServiceImmediately(trusted: Boolean, state: String, detail: String): Boolean =
    !trusted || state == "Rejected" || detail == "paused"

/** Every paired computer (its engine detail) was disconnected here on purpose. */
internal fun onlyPaused(details: List<String>) = details.isNotEmpty() && details.all { it == "paused" }

object Features {
    private lateinit var ctx: Context
    private val main = Handler(Looper.getMainLooper())
    private var lastBattery = -1 to false
    private var lastMw = 0
    private var powerAt = 0L
    private val marketName by lazy { prop("ro.product.marketname").ifEmpty { prop("ro.product.vendor.marketname") } }
    private val replyResults = ReplyTargets<JSONObject>(100, 60_000)
    private val online = LinkedHashMap<String, String>() // paired computers connected now: id -> name

    fun onlineNames(): List<String> = synchronized(online) { online.values.toList() }

    fun start(c: Context) {
        if (::ctx.isInitialized) return
        ctx = c.applicationContext
        Files.init(ctx)
        Sms.init(ctx)
        Calls.init(ctx)
        Phone.init(ctx)
        WidgetData.init(ctx)
        TransferNotices.init(ctx)
        ChatAttach.init(ctx)
        NotifListener.ensure(ctx)
        Thread(::loop, "pb-features").apply { isDaemon = true }.start()
        ctx.registerReceiver(object : BroadcastReceiver() {
            override fun onReceive(c: Context, i: Intent) {
                val now = battery()
                // Only real changes: every 1 % or a plug/unplug.
                if (now.first != lastBattery.first || now.second != lastBattery.second) {
                    lastBattery = now
                    Bridge.broadcast("pb.x.info", info())
                }
            }
        }, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        // A new wallpaper on the phone: every computer draws the new one (its colours change with it).
        if (Build.VERSION.SDK_INT >= 27) {
            ctx.getSystemService(WallpaperManager::class.java).addOnColorsChangedListener({ _, which ->
                if (which and WallpaperManager.FLAG_SYSTEM != 0) Thread {
                    nowFile().delete()
                    wallpaperMessage()?.let { Bridge.broadcast("pb.x.wallpaper", it) }
                    Bridge.broadcast("pb.x.info", info())
                }.start()
            }, main)
        }
    }

    private fun loop() {
        marketName // spawns getprop once, here and not on the main thread
        while (true) {
            val line = try { Bridge.next(5000) } catch (_: Throwable) { null }
            try { powerTick() } catch (_: Exception) { /* a missing reading must not stop the loop */ }
            try { WidgetData.tick() } catch (_: Throwable) {}
            if (line == null) continue
            try {
                handle(JSONObject(line))
            } catch (_: Exception) {
                // a malformed message from a paired device must not stop the loop
            }
        }
    }

    private fun handle(e: JSONObject) {
        when (e.optString("type")) {
            "PeerChanged" -> {
                val p = e.getJSONObject("peer")
                val id = p.getString("id")
                val trusted = p.optBoolean("trusted")
                val connected = trusted && p.optString("state") == "Connected"
                if (trusted) WidgetData.peer(id, p.optString("name"), connected) else WidgetData.forget(id)
                val fresh = synchronized(online) {
                    if (connected) online.put(id, p.optString("name")) == null else { online.remove(id); false }
                }
                if (fresh) hello(id)
                if (!connected) Notifier.controlled(id, "", false) // the computer is gone: so is its session
                // Unpaired, rejected or disconnected on purpose: stop now instead of waiting for it to come back.
                val deliberate = stopServiceImmediately(trusted, p.optString("state"), p.optString("detail"))
                // The foreground service (and its notification) exists only while a computer is connected.
                PbService.update(ctx, onlineNames(), linger = !deliberate)
            }
            "TransferOffer" -> TransferNotices.offer(e)
            "TransferStarted" -> {
                WidgetData.transferStarted(e)
                ChatAttach.started(e)
                TransferNotices.started(e)
            }
            "TransferProgress" -> {
                WidgetData.transferProgress(e)
                TransferNotices.progress(e.getString("id"), e.optLong("done"), e.optLong("total"))
            }
            "TransferFinished" -> {
                WidgetData.transferFinished(e)
                ChatAttach.finished(e)
                TransferNotices.finished(e)
                Files.finished(e.getString("id"))
            }
            "Message" -> {
                val peer = e.getString("peer_id")
                val body = e.optJSONObject("body") ?: JSONObject()
                val kind = e.getString("kind")
                if (kind.startsWith("pb.x.fs.")) return Files.handle(peer, kind, body)
                if (kind.startsWith("pb.x.sms.")) return Sms.handle(peer, kind, body)
                if (kind == "pb.x.call.cmd" || kind == "pb.x.call.dial") return Calls.handle(peer, kind, body)
                if (kind.startsWith("pb.x.phone.")) return Phone.handle(peer, kind, body)
                when (kind) {
                    "pb.x.info.request" -> hello(peer)
                    "pb.x.info" -> WidgetData.info(peer, body)
                    "pb.x.pcmedia.state" -> WidgetData.media(body)
                    "pb.x.phonecontrol" -> Notifier.controlled(peer, synchronized(online) { online[peer] } ?: Tr.t("Un ordenador", "A computer"), body.optBoolean("active"))
                    "pb.x.clip" -> setClipboard(body.optString("text"), synchronized(online) { online[peer] } ?: "")
                    "pb.x.media.cmd" -> main.post { NotifListener.command(body) }
                    "pb.x.media.request" -> NotifListener.mediaState()?.let { Bridge.sendTo(peer, "pb.x.media.state", it) }
                    "pb.x.chat.attach" -> ChatAttach.ask(peer, body)
                    "pb.x.notif.dismiss" -> NotifListener.dismiss(body.optString("key"))
                    "pb.x.notif.action" -> main.post { NotifListener.act(body) }
                    "pb.x.notif.reply" -> main.post {
                        val request = body.optString("request").take(200)
                        val key = "$peer|$request"
                        val now = android.os.SystemClock.elapsedRealtime()
                        val result = (if (request.isEmpty()) null else replyResults.get(key, now)) ?: NotifListener.reply(body).also {
                            if (request.isNotEmpty()) replyResults.put(key, it, now)
                        }
                        Bridge.sendTo(peer, "pb.x.notif.reply.result", result)
                    }
                }
            }
        }
    }

    /**
     * Every paired computer was disconnected here on purpose: there is nothing to wait for until the owner connects
     * one again, so no service runs, whatever the background setting says.
     */
    fun allPaused(): Boolean = try {
        val a = JSONArray(Bridge.peers() ?: "[]")
        val mine = (0 until a.length()).map { a.getJSONObject(it) }.filter { it.optBoolean("trusted") }
        onlyPaused(mine.map { it.optString("detail") })
    } catch (_: Throwable) { false }

    /** Everything a newly connected computer needs to draw this phone. */
    private fun hello(peer: String) {
        Bridge.sendTo(peer, "pb.x.info", info())
        wallpaperMessage()?.let { Bridge.sendTo(peer, "pb.x.wallpaper", it) }
        NotifListener.snapshot()?.let { Bridge.sendTo(peer, "pb.x.notif.snapshot", it) }
        NotifListener.mediaState()?.let { Bridge.sendTo(peer, "pb.x.media.state", it) }
        Calls.snapshot()?.let { Bridge.sendTo(peer, "pb.x.call", it) }
        Bridge.sendTo(peer, "pb.x.phone.state", Phone.state())
    }

    fun phoneBattery(): Pair<Int, Boolean> = if (::ctx.isInitialized) battery() else -1 to false

    private fun battery(): Pair<Int, Boolean> {
        val i = ctx.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED)) ?: return -1 to false
        val level = i.getIntExtra(BatteryManager.EXTRA_LEVEL, -1)
        val scale = i.getIntExtra(BatteryManager.EXTRA_SCALE, 100)
        val plugged = i.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) != 0
        return (if (level < 0) -1 else level * 100 / scale) to plugged
    }

    /** Milliwatts going into the battery now (see [ChargePower]); 0 when not charging. */
    private fun power(): Int {
        val i = ctx.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED)) ?: return 0
        val charging = i.getIntExtra(BatteryManager.EXTRA_STATUS, -1) == BatteryManager.BATTERY_STATUS_CHARGING
        val raw = ctx.getSystemService(BatteryManager::class.java).getLongProperty(BatteryManager.BATTERY_PROPERTY_CURRENT_NOW)
        return ChargePower.milliwatts(raw, i.getIntExtra(BatteryManager.EXTRA_VOLTAGE, 0), charging)
    }

    private fun millivolts(): Int =
        ctx.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))?.getIntExtra(BatteryManager.EXTRA_VOLTAGE, 0) ?: 0

    /** Charging power moves without the level changing, so it has its own small message: every 5 s, real changes only. */
    private fun powerTick() {
        val now = android.os.SystemClock.elapsedRealtime()
        if (now - powerAt < 5000 || onlineNames().isEmpty()) return
        powerAt = now
        val mw = power()
        if (Math.abs(mw - lastMw) >= 300 || (mw == 0) != (lastMw == 0)) {
            lastMw = mw
            Bridge.broadcast("pb.x.power", JSONObject().put("mw", mw).put("mv", millivolts()))
        }
    }

    /** A system property any app may read (`getprop`); empty if the device does not define it. */
    private fun prop(name: String): String = try {
        Runtime.getRuntime().exec(arrayOf("getprop", name)).inputStream.bufferedReader().use { it.readText().trim() }
    } catch (_: Exception) { "" }

    private fun network(): String {
        val cm = ctx.getSystemService(ConnectivityManager::class.java)
        val c = cm.getNetworkCapabilities(cm.activeNetwork) ?: return ""
        return when {
            c.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> "wifi"
            c.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> "ethernet"
            c.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> "cellular"
            else -> ""
        }
    }

    /** Band, link speed, signal and Wi-Fi generation of the current Wi-Fi; empty when not on Wi-Fi. None of these need location. */
    private fun wifi(): JSONObject {
        val o = JSONObject()
        val cm = ctx.getSystemService(ConnectivityManager::class.java)
        val c = cm.getNetworkCapabilities(cm.activeNetwork) ?: return o
        if (!c.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) return o
        @Suppress("DEPRECATION")
        val w = (if (Build.VERSION.SDK_INT >= 31) c.transportInfo as? WifiInfo else null)
            ?: ctx.applicationContext.getSystemService(WifiManager::class.java)?.connectionInfo ?: return o
        if (w.frequency > 0) o.put("mhz", w.frequency)
        if (w.linkSpeed > 0) o.put("mbps", w.linkSpeed)
        if (w.rssi in -126..-1) o.put("rssi", w.rssi)
        if (Build.VERSION.SDK_INT >= 30 && w.wifiStandard > 1) o.put("standard", w.wifiStandard)
        return o
    }

    /** Screen geometry in pixels, so the computer can draw a faithful outline of this phone. */
    private fun screen(): JSONObject {
        val wm = ctx.getSystemService(WindowManager::class.java)
        val o = JSONObject()
        if (Build.VERSION.SDK_INT >= 30) {
            val m = wm.maximumWindowMetrics
            val b = m.bounds
            // Portrait numbers whatever the current rotation.
            o.put("w", minOf(b.width(), b.height())).put("h", maxOf(b.width(), b.height()))
            val ins = m.windowInsets
            if (Build.VERSION.SDK_INT >= 31) {
                ins.getRoundedCorner(RoundedCorner.POSITION_TOP_LEFT)?.let { o.put("radius", it.radius) }
            }
            ins.displayCutout?.boundingRects?.firstOrNull()?.let {
                o.put("cutout", JSONObject().put("x", it.left).put("y", it.top).put("w", it.width()).put("h", it.height()))
            }
        }
        if (!o.has("w")) {
            val metrics = android.util.DisplayMetrics()
            @Suppress("DEPRECATION") wm.defaultDisplay.getRealMetrics(metrics)
            o.put("w", minOf(metrics.widthPixels, metrics.heightPixels)).put("h", maxOf(metrics.widthPixels, metrics.heightPixels))
        }
        // Android 9 and 10: the notch and the corners are there too, only through older doors.
        if (Build.VERSION.SDK_INT in 28..29 && !o.has("cutout")) oldCutout(wm)?.let { o.put("cutout", it) }
        if (!o.has("radius")) {
            val id = ctx.resources.getIdentifier("rounded_corner_radius", "dimen", "android")
            if (id != 0) ctx.resources.getDimensionPixelSize(id).takeIf { it > 0 }?.let { o.put("radius", it) }
        }
        // Physical size of the panel, so each model is described and drawn with its own measures.
        val real = android.util.DisplayMetrics()
        @Suppress("DEPRECATION") wm.defaultDisplay.getRealMetrics(real)
        val upright = real.widthPixels <= real.heightPixels
        val wmm = o.getInt("w") * 25.4 / (if (upright) real.xdpi else real.ydpi)
        val hmm = o.getInt("h") * 25.4 / (if (upright) real.ydpi else real.xdpi)
        // Some vendors report nonsense densities: only a diagonal a phone or tablet can have is sent.
        if (Math.hypot(wmm, hmm) / 25.4 in 3.0..15.0) o.put("wmm", wmm).put("hmm", hmm)
        o.put("density", ctx.resources.displayMetrics.density.toDouble())
        return o
    }

    private fun screenPrefs() = ctx.getSharedPreferences("screen", Context.MODE_PRIVATE)

    private fun cutoutJson(r: android.graphics.Rect) =
        JSONObject().put("x", r.left).put("y", r.top).put("w", r.width()).put("h", r.height())

    /** Android 10 asks the display (only meaningful upright); Android 9 only tells a window (see [rememberCutout]). */
    private fun oldCutout(wm: WindowManager): JSONObject? {
        if (Build.VERSION.SDK_INT >= 29) {
            @Suppress("DEPRECATION") val d = wm.defaultDisplay
            if (d.rotation == android.view.Surface.ROTATION_0) d.cutout?.boundingRects?.firstOrNull()?.let { return cutoutJson(it) }
        }
        return screenPrefs().getString("cutout", null)?.let { JSONObject(it) }
    }

    /** The notch an Android 9 window saw while upright, kept for when only the service is running. */
    fun rememberCutout(r: android.graphics.Rect) {
        if (!::ctx.isInitialized) return
        val json = cutoutJson(r).toString()
        if (screenPrefs().getString("cutout", null) == json) return
        screenPrefs().edit().putString("cutout", json).apply()
        announce()
    }

    fun info(): JSONObject {
        val (level, charging) = battery()
        val fs = StatFs(ctx.filesDir.path)
        return JSONObject()
            .put("kind", "phone")
            .put("manufacturer", Build.MANUFACTURER ?: "")
            .put("model", Build.MODEL ?: "")
            .put("brand", Build.BRAND ?: "")
            .put("device", Build.DEVICE ?: "")
            .put("product", Build.PRODUCT ?: "")
            .put("marketName", marketName)
            .put("os", "Android")
            .put("osVersion", Build.VERSION.RELEASE ?: "")
            .put("battery", JSONObject().put("level", level).put("charging", charging).put("mw", power()).put("mv", millivolts()))
            .put("storage", JSONObject().put("free", fs.availableBytes).put("total", fs.totalBytes))
            .put("network", network())
            .put("wifi", wifi())
            .put("screen", screen())
            .put("wallpaper", JSONObject().put("colors", wallpaperColors()).put("custom", wallpaperFile().exists()))
            .put("notifAccess", NotifListener.enabled(ctx))
            .put("sms", Sms.allowed())
            .put("calls", Calls.allowed())
    }

    /** Tells every connected computer what changed (a switch or a permission in Settings). */
    fun announce() = Bridge.broadcast("pb.x.info", info())

    /**
     * The user's wallpaper, as far as Android lets an ordinary app know it: its dominant colours (no permission
     * needed). The image itself is not readable without a broad storage permission, so the user may pick one.
     */
    private fun wallpaperColors(): JSONArray {
        val a = JSONArray()
        if (Build.VERSION.SDK_INT < 27) return a
        val c = ctx.getSystemService(WallpaperManager::class.java).getWallpaperColors(WallpaperManager.FLAG_SYSTEM) ?: return a
        listOfNotNull(c.primaryColor, c.secondaryColor, c.tertiaryColor).forEach { a.put(it.toArgb()) }
        return a
    }

    private fun wallpaperFile() = File(ctx.filesDir, "wallpaper.jpg")

    private fun nowFile() = File(ctx.cacheDir, "wallpaper-now.jpg")

    /**
     * The phone's wallpaper as a small JPEG that fits one app message: the picture picked in Alero, else the one on
     * the home screen (Android shows it to apps with «Todas las carpetas»; a live wallpaper gives its thumbnail),
     * else the phone's stock picture. Each is drawn once and kept until the wallpaper changes.
     */
    private fun wallpaperMessage(): JSONObject? {
        val f = wallpaperFile().takeIf { it.exists() }
            ?: nowFile().takeIf { it.exists() || draw(homeWallpaper(), it) }
            ?: File(ctx.cacheDir, "stock-wallpaper.jpg").takeIf { it.exists() || draw(stockWallpaper(), it) }
            ?: return null
        return JSONObject().put("jpeg", Base64.encodeToString(f.readBytes(), Base64.NO_WRAP))
    }

    @SuppressLint("MissingPermission") // checked: allFiles() is the permission Android asks for since 13
    private fun homeWallpaper(): Drawable? = try {
        val wm = ctx.getSystemService(WallpaperManager::class.java)
        wm.wallpaperInfo?.loadThumbnail(ctx.packageManager) ?: if (Files.allFiles()) wm.drawable else null
    } catch (_: Exception) { null }

    private fun stockWallpaper(): Drawable? = try {
        ctx.getSystemService(WallpaperManager::class.java).getBuiltInDrawable()
    } catch (_: Exception) { null }

    /** 360 px wide, the quality lowered until it is under 120 KB. */
    private fun draw(d: Drawable?, to: File): Boolean {
        d ?: return false
        return try {
            val width = 360
            val height = (width.toFloat() * d.intrinsicHeight / maxOf(1, d.intrinsicWidth)).toInt().coerceIn(1, 960)
            val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
            d.setBounds(0, 0, width, height)
            d.draw(android.graphics.Canvas(bitmap))
            var out: ByteArray
            var q = 80
            do {
                out = ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.JPEG, q, it) }.toByteArray()
                q -= 15
            } while (out.size > 120_000 && q > 20)
            bitmap.recycle()
            out.size <= 120_000 && run { to.writeBytes(out); true }
        } catch (_: Exception) { false }
    }

    /** Scales the picked image down to a thumbnail the computer can draw inside its phone outline. */
    fun setWallpaper(uri: Uri?): Boolean {
        if (uri == null) {
            wallpaperFile().delete()
            // Back to the phone's own wallpaper (or none the computer can draw).
            Bridge.broadcast("pb.x.wallpaper", wallpaperMessage() ?: JSONObject().put("jpeg", ""))
            return true
        }
        val cr = ctx.contentResolver
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        cr.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, bounds) }
        if (bounds.outWidth <= 0) return false
        var sample = 1
        while (bounds.outWidth / (sample * 2) >= 540) sample *= 2
        val raw = cr.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, BitmapFactory.Options().apply { inSampleSize = sample }) } ?: return false
        val k = minOf(270f / raw.width, 640f / raw.height)
        val bmp = Bitmap.createScaledBitmap(raw, maxOf(1, (raw.width * k).toInt()), maxOf(1, (raw.height * k).toInt()), true)
        var q = 75
        var out: ByteArray
        do {
            out = ByteArrayOutputStream().also { bmp.compress(Bitmap.CompressFormat.JPEG, q, it) }.toByteArray()
            q -= 10
        } while (out.size > 44_000 && q > 15)
        if (out.size > 44_000) return false
        wallpaperFile().writeBytes(out)
        wallpaperMessage()?.let { Bridge.broadcast("pb.x.wallpaper", it) }
        Bridge.broadcast("pb.x.info", info())
        return true
    }

    /** With the app closed nobody adds the copy to its history: written down for the next time it opens (Hub reads it). */
    private fun missed(text: String, from: String) = try {
        val f = File(ctx.filesDir, "pb/clips-missed.json")
        val old = try { JSONArray(f.readText()) } catch (_: Exception) { JSONArray() }
        val all = JSONArray()
        for (i in maxOf(0, old.length() - 29) until old.length()) all.put(old.get(i))
        all.put(JSONObject().put("text", text).put("peer", from).put("time", System.currentTimeMillis()))
        val tmp = File(f.path + ".tmp")
        tmp.writeText(all.toString())
        tmp.renameTo(f)
    } catch (_: Exception) { false }

    /** Writing the clipboard is allowed in the background (only reading is restricted since Android 10). */
    private fun setClipboard(text: String, from: String) {
        if (text.isEmpty() || text.length > 60_000) return
        if (!MainActivity.dart) missed(text, from)
        main.post {
            ctx.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("Alero", text))
        }
    }
}
