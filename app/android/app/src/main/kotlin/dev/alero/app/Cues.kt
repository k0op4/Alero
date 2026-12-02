package dev.alero.app

import android.app.NotificationManager
import android.content.Context
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.SoundPool
import android.os.Build
import android.os.VibrationAttributes
import android.os.VibrationEffect
import android.os.VibrationEffect.Composition
import android.os.Vibrator

/** How a batch of files ended, for the ear and the hand. */
internal enum class Cue { SENT, RECEIVED, FAILED }

/**
 * The sound (tools/make-sounds.py) and vibration of a transfer that ended. They behave as a notification's: silent and
 * vibrate modes, Do Not Disturb and the notification volume apply, and so do the two switches in Ajustes.
 */
internal object Cues {
    private lateinit var ctx: Context
    private val attrs = AudioAttributes.Builder()
        .setUsage(AudioAttributes.USAGE_NOTIFICATION).setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION).build()
    private val pool by lazy { SoundPool.Builder().setMaxStreams(2).setAudioAttributes(attrs).build() }
    private lateinit var sounds: Map<Cue, Int>

    /** Loads the sounds ahead: the first one must not come late. */
    fun init(c: Context) {
        ctx = c.applicationContext
        sounds = mapOf(
            Cue.SENT to pool.load(ctx, R.raw.cue_sent, 1),
            Cue.RECEIVED to pool.load(ctx, R.raw.cue_received, 1),
            Cue.FAILED to pool.load(ctx, R.raw.cue_failed, 1),
        )
    }

    fun play(cue: Cue) {
        if (!::sounds.isInitialized) return
        val nm = ctx.getSystemService(NotificationManager::class.java)
        if (nm.currentInterruptionFilter > NotificationManager.INTERRUPTION_FILTER_ALL) return
        // Not into a call.
        if (Prefs.sounds(ctx) && ctx.getSystemService(AudioManager::class.java).mode == AudioManager.MODE_NORMAL) {
            pool.play(sounds.getValue(cue), 1f, 1f, 1, 0, 1f)
        }
        if (Prefs.haptics(ctx)) vibrate(cue)
    }

    private fun vibrate(cue: Cue) {
        val v = ctx.getSystemService(Vibrator::class.java) ?: return
        if (!v.hasVibrator()) return
        val e = rich(v, cue) ?: plain(cue)
        if (Build.VERSION.SDK_INT >= 33) v.vibrate(e, VibrationAttributes.createForUsage(VibrationAttributes.USAGE_NOTIFICATION))
        else @Suppress("DEPRECATION") v.vibrate(e, attrs)
    }

    /** Crisp primitives, in time with the notes of the sound; null where the motor does not have them. */
    private fun rich(v: Vibrator, cue: Cue): VibrationEffect? {
        if (Build.VERSION.SDK_INT < 30) return null
        val steps = when (cue) { // primitive, strength, pause before it (ms)
            Cue.SENT -> listOf(Triple(Composition.PRIMITIVE_TICK, .5f, 0), Triple(Composition.PRIMITIVE_CLICK, .6f, 55))
            Cue.RECEIVED -> listOf(Triple(Composition.PRIMITIVE_CLICK, .55f, 0), Triple(Composition.PRIMITIVE_CLICK, .9f, 100))
            Cue.FAILED -> listOf(
                Triple(Composition.PRIMITIVE_CLICK, .8f, 0), Triple(Composition.PRIMITIVE_CLICK, .8f, 90), Triple(Composition.PRIMITIVE_QUICK_FALL, .7f, 60),
            )
        }
        if (!v.areAllPrimitivesSupported(*steps.map { it.first }.distinct().toIntArray())) return null
        return VibrationEffect.startComposition().apply { steps.forEach { (p, strength, pause) -> addPrimitive(p, strength, pause) } }.compose()
    }

    /** The same rhythm in short pulses; a motor without amplitude control gives them all at its own strength. */
    private fun plain(cue: Cue): VibrationEffect = when (cue) {
        Cue.SENT -> VibrationEffect.createWaveform(longArrayOf(0, 10, 50, 14), intArrayOf(0, 70, 0, 110), -1)
        Cue.RECEIVED -> VibrationEffect.createWaveform(longArrayOf(0, 14, 95, 20), intArrayOf(0, 90, 0, 160), -1)
        Cue.FAILED -> VibrationEffect.createWaveform(longArrayOf(0, 24, 90, 24, 70, 40), intArrayOf(0, 150, 0, 150, 0, 110), -1)
    }
}
