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
    }

    val files = LinkedHashMap<String, Item>()
    /** The notification's id comes from its first file. */
    val first get() = files.keys.first()
    val running get() = files.filterValues { !it.over }
    val over get() = files.values.count { it.over }
    val ok get() = files.filterValues { it.ok }
    val failed get() = files.values.count { it.over && !it.ok && !it.cancelled }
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
