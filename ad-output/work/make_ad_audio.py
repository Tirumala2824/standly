"""Synthesize a high-energy 64.0s 120 BPM Gen Z commercial soundtrack + SFX.

Pure Python stdlib — zero licensed audio, zero external deps.
Key: G major / E minor (bright, crisp, upbeat viral ad energy).
"""
from __future__ import annotations

import math
import random
import struct
import wave
from pathlib import Path

SR = 44100
DURATION = 64.0
BPM = 120.0
BEAT = 60.0 / BPM  # 0.5s exact
N_SAMPLES = int(SR * DURATION)

CUT_TIMES = [0.0, 4.0, 18.0, 36.0, 48.0, 57.0]
POP_TIMES = [
    # Agent call turns (4s - 18s)
    6.5, 9.0, 11.5, 14.0,
    # Mobile real-time Q&A pops (18s - 36s)
    20.5, 22.5, 24.5, 26.5, 29.0, 31.0,
    # Proof flashes (36s - 48s)
    38.0, 40.5,
]
VERIFY_CHIME = 44.0
FINAL_HIT = 57.0


def midi_to_hz(m: float) -> float:
    return 440.0 * (2.0 ** ((m - 69.0) / 12.0))


def clamp(x: float, lo: float = -1.0, hi: float = 1.0) -> float:
    return lo if x < lo else (hi if x > hi else x)


def main() -> None:
    rng = random.Random(2026)
    left = [0.0] * N_SAMPLES
    right = [0.0] * N_SAMPLES

    def add(idx: int, lv: float, rv: float) -> None:
        if 0 <= idx < N_SAMPLES:
            left[idx] += lv
            right[idx] += rv

    # Energetic pop chord loop: G -> D -> Em -> C (2s each = 1 bar per chord!)
    chords = [
        (55, 59, 62, 67),  # G
        (50, 54, 57, 62),  # D
        (52, 55, 59, 64),  # Em
        (48, 52, 55, 60),  # C
    ]
    bass_notes = [43, 38, 40, 36]
    arps = [
        [67, 71, 74, 79, 74, 71, 79, 83],
        [62, 66, 69, 74, 69, 66, 74, 78],
        [64, 67, 71, 76, 71, 67, 76, 79],
        [60, 64, 67, 72, 67, 64, 72, 76],
    ]

    total_beats = int(DURATION / BEAT)
    for b in range(total_beats):
        t0 = b * BEAT
        s0 = int(t0 * SR)
        bar_beat = b % 4
        # Hook builds up (0-4s), full energy drop (4-57s), clean outro (57-64s)
        in_drop = 4.0 <= t0 < 57.0
        gain = 0.55 if t0 < 4.0 else (max(0.12, (DURATION - t0) / 7.0) if t0 >= 57.0 else 1.05)

        # Snappy punchy kick on every beat in the drop!
        if in_drop or (t0 < 4.0 and bar_beat == 0) or t0 == 57.0:
            klen = int(0.17 * SR)
            ph = 0.0
            for i in range(klen):
                dt = i / SR
                f = 165.0 * math.exp(-dt * 32.0) + 48.0
                ph += 2.0 * math.pi * f / SR
                v = math.sin(ph) * math.exp(-dt * 15.0) * 0.45 * gain
                add(s0 + i, v, v)

        # Crisp clap on beats 1 and 3
        if in_drop and bar_beat in (1, 3):
            clen = int(0.12 * SR)
            for i in range(clen):
                dt = i / SR
                noise = (rng.random() * 2.0 - 1.0) * math.exp(-dt * 34.0)
                snap = math.sin(2.0 * math.pi * 240.0 * dt) * math.exp(-dt * 45.0)
                v = (noise * 0.16 + snap * 0.09) * gain
                add(s0 + i, v * 0.94, v * 1.06)

        # Driving sixteenth/eighth hi-hat groove
        if in_drop:
            for sub in (0, 1):
                hs = s0 + int(sub * (BEAT / 2.0) * SR)
                hlen = int((0.032 if sub == 0 else 0.052) * SR)
                hg = (0.048 if sub == 0 else 0.088) * gain
                prev = 0.0
                for i in range(hlen):
                    dt = i / SR
                    raw = rng.random() * 2.0 - 1.0
                    hp = raw - prev
                    prev = raw
                    v = hp * math.exp(-dt * 52.0) * hg
                    add(hs + i, v * (0.85 if sub else 1.1), v * (1.1 if sub else 0.85))

    # Hook snare roll buildup (2.5s -> 4.0s)
    for k in range(12):
        rt = 2.5 + k * 0.125
        s0 = int(rt * SR)
        amp = 0.06 + 0.16 * (k / 11.0)
        for i in range(int(0.08 * SR)):
            dt = i / SR
            v = (rng.random() * 2.0 - 1.0) * math.exp(-dt * 40.0) * amp
            add(s0 + i, v, v)

    # Bouncy synth bass
    total_eighths = int(DURATION / (BEAT / 2.0))
    for e in range(total_eighths):
        t0 = e * (BEAT / 2.0)
        if t0 < 4.0 or t0 >= 57.0:
            continue
        ci = int(t0 // 2.0) % len(chords)
        step = e % 4
        if step == 1:
            continue
        hz = midi_to_hz(bass_notes[ci] + (12 if step == 3 else 0))
        s0 = int(t0 * SR)
        for i in range(int(0.20 * SR)):
            dt = i / SR
            env = min(1.0, dt / 0.006) * math.exp(-dt * 12.0)
            osc = math.sin(2.0 * math.pi * hz * dt) * 0.72 + math.sin(4.0 * math.pi * hz * dt) * 0.28
            v = osc * env * 0.23
            add(s0 + i, v, v)

    # Bright rhythmic synth stabs + arp
    for e in range(total_eighths):
        t0 = e * (BEAT / 2.0)
        if t0 >= 62.0:
            continue
        ci = int(t0 // 2.0) % len(chords)
        hz = midi_to_hz(arps[ci][e % 8])
        s0 = int(t0 * SR)
        g = 0.05 if t0 < 4.0 else (0.095 if 18.0 <= t0 < 36.0 else (0.065 if t0 >= 57.0 else 0.078))
        pan = 0.28 if e % 2 == 0 else 0.72
        for i in range(int(0.16 * SR)):
            dt = i / SR
            env = min(1.0, dt / 0.004) * math.exp(-dt * 18.0)
            osc = math.sin(2.0 * math.pi * hz * dt) * 0.7 + math.sin(6.0 * math.pi * hz * dt) * 0.3
            v = osc * env * g
            add(s0 + i, v * (1.0 - pan), v * pan)

        # Warm chord stab on downbeat of each bar
        if e % 8 == 0 and t0 < 57.0:
            notes = chords[ci]
            for i in range(int(0.42 * SR)):
                dt = i / SR
                env = min(1.0, dt / 0.01) * math.exp(-dt * 5.0)
                w = sum(math.sin(2.0 * math.pi * midi_to_hz(m) * dt) for m in notes) / len(notes)
                v = w * env * 0.14
                add(s0 + i, v * 0.95, v * 1.05)

    # Transition whooshes
    for ct in CUT_TIMES[1:]:
        rs0 = int((ct - 0.26) * SR)
        rlen = int(0.26 * SR)
        for i in range(rlen):
            frac = i / rlen
            n = (rng.random() * 2.0 - 1.0) * (frac ** 2.2) * 0.09
            add(rs0 + i, n * 0.9, n * 1.1)

    # Crisp UI pops on call turns & mobile chat turns
    pop_notes = [79, 83, 86, 81, 79, 83, 86, 88, 79, 83, 86, 91]
    for pt, mn in zip(POP_TIMES, pop_notes):
        s0 = int(pt * SR)
        hz = midi_to_hz(mn)
        for i in range(int(0.085 * SR)):
            dt = i / SR
            f = hz * (1.0 + 0.2 * math.exp(-dt * 45.0))
            v = math.sin(2.0 * math.pi * f * dt) * math.exp(-dt * 36.0) * 0.12
            add(s0 + i, v, v)

    # Verify sparkle chime
    for off, mn in ((0.0, 79), (0.07, 83), (0.14, 86), (0.21, 91)):
        s0 = int((VERIFY_CHIME + off) * SR)
        hz = midi_to_hz(mn)
        for i in range(int(0.45 * SR)):
            dt = i / SR
            v = math.sin(2.0 * math.pi * hz * dt) * math.exp(-dt * 8.0) * 0.11
            add(s0 + i, v, v)

    # Big warm final CTA chord hit (57s -> 64s)
    fs0 = int(FINAL_HIT * SR)
    for i in range(int(6.5 * SR)):
        dt = i / SR
        env = min(1.0, dt / 0.015) * math.exp(-dt * 0.65)
        w = sum(math.sin(2.0 * math.pi * midi_to_hz(m) * dt) for m in (55, 59, 62, 67, 74)) / 5.0
        v = w * env * 0.24
        add(fs0 + i, v, v)

    out_path = Path(__file__).resolve().parent / "ad_soundtrack.wav"
    with wave.open(str(out_path), "wb") as wf:
        wf.setnchannels(2)
        wf.setsampwidth(2)
        wf.setframerate(SR)
        buf = bytearray()
        for i in range(N_SAMPLES):
            lv = clamp(math.tanh(left[i] * 1.18) * 0.92)
            rv = clamp(math.tanh(right[i] * 1.18) * 0.92)
            buf += struct.pack("<hh", int(lv * 32767), int(rv * 32767))
        wf.writeframes(buf)

    print(f"Wrote {out_path} ({DURATION:.1f}s, {SR}Hz stereo)")


if __name__ == "__main__":
    main()
