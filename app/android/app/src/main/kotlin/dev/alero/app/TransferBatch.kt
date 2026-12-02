package dev.alero.app

/**
 * Files that travel together, as one notification: everything sent to (or received from) one computer in one go. It
 * is over when all of them are. No Android here, so it is tested on its own.
 */
internal class TransferBatch(val peer: String, val peerName: String, val incoming: Boolean) {
    class Item(val name: String, var total: Long) {
        var done = 0L
        var path = ""
        var over = false
        var ok = false
        var cancelled = false
        /** Nobody here is waiting for it (a computer took it, or it goes to a chat that says so itself). */
        var hushed = false
    }

    val files = LinkedHashMap<String, Item>()
    /** The notification's id comes from its first file. */
    val first get() = files.keys.first()
    val running get() = files.filterValues { !it.over }
    val over get() = files.values.count { it.over }
    val ok get() = files.filterValues { it.ok }
    val failed get() = files.values.count { it.over && !it.ok && !it.cancelled }
    /** What its end sounds like. A failure is heard even if other files got there; a cancelled file is no news. */
    val cue: Cue? get() {
        val heard = files.values.filter { !it.hushed }
        return when {
            heard.any { it.over && !it.ok && !it.cancelled } -> Cue.FAILED
            heard.none { it.ok } -> null
            else -> if (incoming) Cue.RECEIVED else Cue.SENT
        }
    }
    val bytes get() = files.values.sumOf { it.total }
    val bytesDone get() = files.values.sumOf { if (it.over) it.total else minOf(it.done, it.total) }

    /** Thousandths of the whole; files of 0 bytes count one by one. */
    val permille: Int get() = when {
        files.isEmpty() -> 0
        bytes > 0 -> (bytesDone * 1000 / bytes).toInt()
        else -> over * 1000 / files.size
    }

    fun start(id: String, name: String, total: Long) { files[id] = Item(name, total) }

    fun end(id: String, ok: Boolean, cancelled: Boolean, path: String) {
        files[id]?.let { it.over = true; it.ok = ok; it.cancelled = cancelled; it.path = path }
    }
}
