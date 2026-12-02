package dev.alero.app

import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.io.RandomAccessFile
import java.nio.ByteBuffer
import java.security.MessageDigest
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/**
 * A file of any size in the vault: AES-256-GCM in chunks, under a key of its own that lives in the file's sealed record
 * (VaultCrypto). Each chunk is bound to its place and to being the last one or not, so a file that was cut, reordered or
 * altered does not open. No Android here, so it is tested on its own.
 */
internal object VaultBlob {
    const val CHUNK = 1 shl 20
    private const val TAG = 16
    private val MAGIC = "AVB1".toByteArray()

    class Sealed(val key: ByteArray, val size: Long, val sha256: ByteArray)

    private fun cipher(mode: Int, key: ByteArray, index: Long, last: Boolean): Cipher =
        Cipher.getInstance("AES/GCM/NoPadding").apply {
            // The key is never used for another file: the chunk's number is a nonce that cannot repeat.
            init(mode, SecretKeySpec(key, "AES"), GCMParameterSpec(8 * TAG, ByteBuffer.allocate(12).putInt(0).putLong(index).array()))
            updateAAD(MAGIC)
            updateAAD(byteArrayOf(if (last) 1 else 0))
        }

    /** Fills [buf] unless the stream ends first; how much it holds. */
    private fun fill(input: InputStream, buf: ByteArray): Int {
        var n = 0
        while (n < buf.size) {
            val r = input.read(buf, n, buf.size - n)
            if (r < 0) break
            n += r
        }
        return n
    }

    /** Encrypts all of [input] into [dest], on the disk for real when it returns. Nothing is left behind if it fails. */
    fun seal(input: InputStream, dest: File): Sealed {
        val key = ByteArray(32).also(SecureRandom()::nextBytes)
        val sha = MessageDigest.getInstance("SHA-256")
        val partial = File(dest.path + ".partial")
        var size = 0L
        try {
            FileOutputStream(partial).use { out ->
                out.write(MAGIC)
                var now = ByteArray(CHUNK)
                var next = ByteArray(CHUNK)
                var n = fill(input, now)
                var index = 0L
                while (true) {
                    // One chunk ahead: the last one has to be known when it is sealed.
                    val m = if (n < CHUNK) 0 else fill(input, next)
                    sha.update(now, 0, n)
                    size += n
                    out.write(cipher(Cipher.ENCRYPT_MODE, key, index++, m == 0).doFinal(now, 0, n))
                    if (m == 0) break
                    now = next.also { next = now }
                    n = m
                }
                out.fd.sync()
            }
            if (!partial.renameTo(dest)) throw IOException("rename failed")
        } finally {
            partial.delete()
        }
        return Sealed(key, size, sha.digest())
    }

    /** Decrypts into [out]; throws unless the whole file is exactly what was sealed. */
    fun open(file: File, key: ByteArray, out: OutputStream) {
        Reader(file, key).use { r -> for (i in 0 until r.chunks) out.write(r.chunk(i)) }
    }

    /** Does [file] decrypt, all of it, to these contents? */
    fun verify(file: File, key: ByteArray, size: Long, sha256: ByteArray): Boolean = try {
        val sha = MessageDigest.getInstance("SHA-256")
        var n = 0L
        open(file, key, object : OutputStream() {
            override fun write(b: Int) = write(byteArrayOf(b.toByte()), 0, 1)
            override fun write(b: ByteArray, off: Int, len: Int) { sha.update(b, off, len); n += len }
        })
        n == size && MessageDigest.isEqual(sha.digest(), sha256)
    } catch (_: Exception) { false }

    /** Any part of it, without decrypting the rest (a video that is being watched). */
    class Reader(file: File, private val key: ByteArray) : AutoCloseable {
        private val f = RandomAccessFile(file, "r")
        private val body = f.length() - MAGIC.size
        val chunks = (body + CHUNK + TAG - 1) / (CHUNK + TAG)
        val size = body - chunks * TAG
        /** A video's picture and sound are read in turns from places apart: a few chunks, or each turn decrypts again. */
        private val cache = object : LinkedHashMap<Long, ByteArray>(8, 0.75f, true) {
            override fun removeEldestEntry(e: MutableMap.MutableEntry<Long, ByteArray>) = size > 4
        }

        init {
            try {
                val magic = ByteArray(MAGIC.size)
                f.readFully(magic)
                if (!magic.contentEquals(MAGIC) || chunks < 1 || size < 0) throw IOException("not a vault file")
            } catch (e: Exception) {
                f.close()
                throw e
            }
        }

        fun chunk(index: Long): ByteArray {
            cache[index]?.let { return it }
            val at = index * (CHUNK + TAG)
            val sealed = ByteArray(minOf((CHUNK + TAG).toLong(), body - at).toInt())
            f.seek(MAGIC.size + at)
            f.readFully(sealed)
            return cipher(Cipher.DECRYPT_MODE, key, index, index == chunks - 1).doFinal(sealed).also { cache[index] = it }
        }

        /** Like MediaDataSource.readAt: how much was read, -1 at the end. */
        fun readAt(position: Long, out: ByteArray, offset: Int, length: Int): Int {
            if (position >= size) return -1
            var done = 0
            while (done < length && position + done < size) {
                val at = position + done
                val c = chunk(at / CHUNK)
                val from = (at % CHUNK).toInt()
                val n = minOf(length - done, c.size - from)
                c.copyInto(out, offset + done, from, from + n)
                done += n
            }
            return done
        }

        override fun close() = f.close()
    }
}
