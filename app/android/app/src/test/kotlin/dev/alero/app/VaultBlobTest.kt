package dev.alero.app

import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.InputStream
import java.util.Random

class VaultBlobTest {
    private val dir = File(System.getProperty("java.io.tmpdir"), "alero-vault-${System.nanoTime()}").apply { mkdirs() }
    private val file = File(dir, "x.avb")

    @After fun clean() { dir.deleteRecursively() }

    private fun bytes(n: Int) = ByteArray(n).also { Random(n.toLong()).nextBytes(it) }
    private fun open(key: ByteArray) = ByteArrayOutputStream().also { VaultBlob.open(file, key, it) }.toByteArray()

    @Test fun everySizeComesBackWhole() {
        val c = VaultBlob.CHUNK
        for (n in listOf(0, 1, c - 1, c, c + 1, 2 * c, 2 * c + 12345)) {
            val data = bytes(n)
            val s = VaultBlob.seal(data.inputStream(), file)
            assertEquals(n.toLong(), s.size)
            assertArrayEquals("$n", data, open(s.key))
            assertTrue(VaultBlob.verify(file, s.key, s.size, s.sha256))
            assertFalse(File(file.path + ".partial").exists())
        }
    }

    @Test fun aStreamThatGivesLittleAtATimeIsReadWhole() {
        val data = bytes(VaultBlob.CHUNK + 777)
        val slow = object : InputStream() {
            val src = data.inputStream()
            override fun read() = src.read()
            override fun read(b: ByteArray, off: Int, len: Int) = src.read(b, off, minOf(len, 4099))
        }
        assertArrayEquals(data, open(VaultBlob.seal(slow, file).key))
    }

    @Test fun anythingAlteredCutOrReorderedDoesNotOpen() {
        val c = VaultBlob.CHUNK + 16
        val s = VaultBlob.seal(bytes(3 * VaultBlob.CHUNK).inputStream(), file)
        val good = file.readBytes()
        fun refused(b: ByteArray) {
            file.writeBytes(b)
            assertThrows(Exception::class.java) { open(s.key) }
            assertFalse(VaultBlob.verify(file, s.key, s.size, s.sha256))
        }
        refused(good.copyOf().also { it[100] = (it[100] + 1).toByte() })
        refused(good.copyOf(4 + c)) // only the first chunks: cut where one ends
        refused(good.copyOf(4 + 2 * c))
        refused(good.copyOf(good.size - 1))
        refused(good + ByteArray(20))
        refused(good.copyOfRange(0, 4) + good.copyOfRange(4 + c, 4 + 2 * c) + good.copyOfRange(4, 4 + c) + good.copyOfRange(4 + 2 * c, good.size))
        refused(ByteArray(0))
        file.writeBytes(good)
        assertThrows(Exception::class.java) { open(ByteArray(32)) }
        // Another file's contents never pass for these.
        assertFalse(VaultBlob.verify(file, s.key, s.size, ByteArray(32)))
        assertFalse(VaultBlob.verify(file, s.key, s.size + 1, s.sha256))
    }

    @Test fun aFailedReadLeavesNothing() {
        val bad = object : InputStream() {
            var n = 0
            override fun read() = throw java.io.IOException("gone")
            override fun read(b: ByteArray, off: Int, len: Int): Int { if (n++ > 2) throw java.io.IOException("gone"); return len }
        }
        assertThrows(java.io.IOException::class.java) { VaultBlob.seal(bad, file) }
        assertEquals(0, dir.list()!!.size)
    }

    @Test fun anyPartCanBeReadAlone() {
        val c = VaultBlob.CHUNK
        val data = bytes(2 * c + 500)
        val s = VaultBlob.seal(data.inputStream(), file)
        VaultBlob.Reader(file, s.key).use { r ->
            assertEquals(data.size.toLong(), r.size)
            for ((at, len) in listOf(0 to 10, c - 5 to 10, 2 * c to 400, c - 1 to c + 2)) {
                val out = ByteArray(len + 3)
                assertEquals(len, r.readAt(at.toLong(), out, 3, len))
                assertArrayEquals(data.copyOfRange(at, at + len), out.copyOfRange(3, len + 3))
            }
            val tail = ByteArray(100)
            assertEquals(7, r.readAt(data.size - 7L, tail, 0, 100))
            assertEquals(-1, r.readAt(data.size.toLong(), tail, 0, 100))
        }
    }
}
