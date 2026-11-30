# Placeholder music bed: slow, soft piano-like chords over a warm pad, about 66 BPM, no drums.
import wave

import numpy as np

SR = 48000
LENGTH = 34.0
t_all = np.arange(int(SR * LENGTH)) / SR
out = np.zeros_like(t_all)


def hz(midi):
    return 440.0 * 2 ** ((midi - 69) / 12)


def pad(notes, start, dur):
    i0, i1 = int(start * SR), int((start + dur) * SR)
    t = np.arange(i1 - i0) / SR
    env = np.minimum(1, t / 2.5) * np.minimum(1, (dur - t) / 2.5)
    s = np.zeros_like(t)
    for n in notes:
        for detune in (-0.12, 0.0, 0.12):
            f = hz(n + detune)
            s += np.sin(2 * np.pi * f * t) + 0.25 * np.sin(2 * np.pi * 2 * f * t)
    out[i0:i1] += 0.05 * env * s


def piano(note, start, vel=1.0):
    dur = 5.0
    i0 = int(start * SR)
    i1 = min(len(out), i0 + int(dur * SR))
    t = np.arange(i1 - i0) / SR
    f = hz(note)
    env = (1 - np.exp(-t / 0.01)) * np.exp(-t / 1.6)
    s = np.sin(2 * np.pi * f * t) + 0.35 * np.sin(2 * np.pi * 2 * f * t) * np.exp(-t / 0.6) + 0.12 * np.sin(2 * np.pi * 3 * f * t) * np.exp(-t / 0.3)
    out[i0:i1] += 0.16 * vel * env * s


# Fmaj7, Cmaj7/E, Am7, Gsus2: 8.5 s each.
chords = [
    ([41, 53, 57, 60, 64], [65, 69, 72, 76]),
    ([40, 52, 55, 59, 64], [64, 67, 71, 72]),
    ([45, 52, 57, 60, 64], [64, 69, 72, 76]),
    ([43, 50, 55, 57, 62], [62, 67, 69, 74]),
]
beat = 60 / 66
for i, (low, arp) in enumerate(chords):
    start = i * 8.5
    pad(low, start, 9.5 if i < 3 else LENGTH - start)
    for j, n in enumerate(arp + arp[::-1][1:3]):
        piano(n, start + 0.4 + j * beat * 1.5, vel=0.8 if j else 1.0)
piano(53, 33.0, 0.0)

# A simple room: a few decaying echoes, then soften the top end.
wet = out.copy()
for delay, gain in ((0.031, 0.5), (0.053, 0.4), (0.089, 0.32), (0.137, 0.25), (0.211, 0.18), (0.307, 0.12)):
    d = int(delay * SR)
    wet[d:] += gain * out[:-d]
kernel = np.ones(9) / 9
wet = np.convolve(wet, kernel, mode="same")
fade = np.minimum(1, t_all / 1.5) * np.minimum(1, (LENGTH - t_all) / 3.0)
wet *= fade
wet /= np.max(np.abs(wet)) * 1.25
stereo = np.stack([wet, np.roll(wet, int(0.012 * SR))], axis=1)
with wave.open("music/bed.wav", "wb") as w:
    w.setnchannels(2)
    w.setsampwidth(2)
    w.setframerate(SR)
    w.writeframes((stereo * 32767).astype("<i2").tobytes())
print("bed.wav", LENGTH, "s")
