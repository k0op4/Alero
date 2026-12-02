"""Synthesizes Alero's cues (sent, received, failed): original, no samples. Needs numpy (only to run this).

    python tools/make-sounds.py    writes app/android/app/src/main/res/raw/cue_*.wav

The phone plays the WAVs and the computer's daemon embeds them.
"""

import wave
from pathlib import Path

import numpy as np

RATE = 44100
OUT = Path(__file__).resolve().parent.parent / "app/android/app/src/main/res/raw"

NAMES = {"C": 0, "C#": 1, "D": 2, "Eb": 3, "E": 4, "F": 5, "F#": 6, "G": 7, "Ab": 8, "A": 9, "Bb": 10, "B": 11}


def hz(note):
    return 440.0 * 2 ** ((NAMES[note[:-1]] + 12 * (int(note[-1]) + 1) - 69) / 12)


def ramp(t, seconds):
    """0 to 1 with no corner at either end."""
    return 0.5 - 0.5 * np.cos(np.pi * np.clip(t / seconds, 0, 1))


# One note at f, struck at t = 0 with strength v.


def kalimba(t, f, v):
    """A plucked tine: pure body, a glassy overtone that dies at once, and the thumb's soft knock."""
    body = np.sin(2 * np.pi * f * t) * np.exp(-t / (0.42 * (440 / f) ** 0.4))
    octave = 0.13 * np.sin(2 * np.pi * 2 * f * t + 0.4) * np.exp(-t / 0.16)
    tine = 0.07 * v * np.sin(2 * np.pi * 5.4 * f * t) * np.exp(-t / 0.028)
    knock = 0.16 * v * np.sin(2 * np.pi * 196 * t) * np.exp(-t / 0.018)
    return (body + octave + tine + knock) * ramp(t, 0.003)


def pad(t, f, seconds):
    """A breath of strings under the notes: four detuned voices that swell and leave."""
    out = sum(np.sin(2 * np.pi * f * 2 ** (c / 1200) * t + p) for c, p in ((-6, 0), (-2, 1.7), (2.5, 3.1), (6.5, 4.4)))
    return 0.25 * out * ramp(t, seconds * 0.3) * (1 - ramp(t - seconds * 0.35, seconds * 0.65))


def reverb(x, seed, tail=0.55, dark=2600.0):
    """A small, warm hall: exponentially fading noise, darker as it fades, 14 ms after the note."""
    rng = np.random.default_rng(seed)
    n = int(tail * 1.6 * RATE)
    t = np.arange(n) / RATE
    noise = rng.standard_normal(n) * np.exp(-t / (tail / 3.2)) * ramp(t, 0.02)
    spectrum = np.fft.rfft(noise)
    f = np.fft.rfftfreq(n, 1 / RATE)
    spectrum *= 1 / (1 + (f / dark) ** 2) * (1 - np.exp(-((f / 260) ** 2)))  # no hiss, no mud
    ir = np.concatenate([np.zeros(int(0.014 * RATE)), np.fft.irfft(spectrum, n)])
    ir /= np.sqrt(np.sum(ir**2))
    size = len(x) + len(ir)
    return np.fft.irfft(np.fft.rfft(x, size) * np.fft.rfft(ir, size), size)[: len(x)]


def render(inst, notes, chord, seconds, wet, swell=0.0):
    """`notes`: (start, note, strength, pan -1..1). `chord`: the pad's notes, at level `swell`. Returns stereo."""
    n = int(seconds * RATE)
    t = np.arange(n) / RATE
    left, right = np.zeros(n), np.zeros(n)
    for at, note, v, pan in notes:
        i = int(at * RATE)
        s = np.zeros(n)
        s[i:] = v * inst(t[: n - i], hz(note), v)
        left += s * np.sqrt((1 - pan) / 2)
        right += s * np.sqrt((1 + pan) / 2)
    for k, note in enumerate(chord):
        p = swell * pad(t, hz(note), seconds * 0.8)
        left += p * (0.8 if k % 2 else 0.6)
        right += p * (0.6 if k % 2 else 0.8)
    mix = np.stack([left + wet * reverb(left, 1), right + wet * reverb(right, 2)])
    end = int(0.3 * RATE)
    mix[:, -end:] *= ramp(np.arange(end)[::-1] / RATE, 0.3)
    return mix


# D major pentatonic: every note agrees with every other.
CUES = dict(
    sent=(kalimba, [(0, "D5", 0.6, -0.3), (0.075, "A5", 0.75, 0.1), (0.15, "D6", 0.8, 0.35)], [], 1.0, 0.30),
    received=(kalimba, [(0, "A5", 0.6, 0.3), (0.095, "F#5", 0.65, -0.3), (0.19, "B5", 0.7, 0.2), (0.30, "D6", 0.9, 0)], ["D4", "A4", "F#4"], 1.5, 0.34, 0.07),
    failed=(kalimba, [(0, "F#5", 0.7, 0.15), (0.16, "D5", 0.75, -0.15), (0.16, "B4", 0.55, 0)], [], 1.1, 0.26),
)
# Loudness each cue is brought to (RMS of its loudest 200 ms, dBFS): a failure must not be louder than good news.
LEVEL = dict(sent=-24.0, received=-23.0, failed=-24.5)


def write(path, mix, level):
    window = int(0.2 * RATE)
    power = np.convolve((mix**2).mean(0), np.ones(window) / window, "valid").max()
    mix = mix * 10 ** (level / 20) / np.sqrt(power)
    peak = np.abs(mix).max()
    assert peak < 0.7, f"{path}: too close to clipping ({peak:.2f})"
    pcm = np.round(mix.T * 32767).astype("<i2")
    assert abs(pcm[0]).max() <= 1 and abs(pcm[-1]).max() <= 1, f"{path}: must start and end in silence (no click)"
    with wave.open(str(path), "wb") as w:
        w.setnchannels(2)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(pcm.tobytes())
    print(f"{path.name:24} {len(pcm) / RATE:.2f} s  peak {20 * np.log10(peak):6.1f} dBFS  {pcm.nbytes // 1024} KB")


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    for cue, spec in CUES.items():
        write(OUT / f"cue_{cue}.wav", render(*spec), LEVEL[cue])
