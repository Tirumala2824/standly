"""Synthesize an original upbeat 72s 120 BPM instrumental track + beat-synced UI SFX.

Pure Python stdlib (wave/math/struct/random) — zero external dependencies, zero licensed audio.
Key: F major / D minor (bright, playful, Neo-Studio energy).
"""
from __future__ import annotations

import math
import random
import struct
import wave
from pathlib import Path

SR = 44100
DURATION = 72.0
BPM = 120.0
BEAT = 60.0 / BPM  # 0.5s per beat
N_SAMPLES = int(SR * DURATION)

# Exact storyboard cut times (seconds) — all on the 120 BPM beat grid.
CUT_TIMES = [0.0, 4.0, 10.0, 18.0, 32.0, 44.0, 55.0, 64.0]
# Realtime conversation pop cues inside Scene 4 (18s - 32s)
CONV_POPS = [18.5, 20.0, 22.0, 23.5, 26.5, 28.0, 30.0]
# Verify click chime inside Scene 5
VERIFY_CHIME = 41.0


def midi_to_hz(m: float) -> float:
    return 440.0 * (2.0 ** ((m - 69.0) / 12.0))


def clamp(x: float, lo: float = -1.0, hi: float = 1.0) -> float:
    return lo if x < lo else (hi if x > hi else x)


def main() -> None:
    rng = random.Random(42)
    left = [0.0] * N_SAMPLES
    right = [0.0] * N_SAMPLES

    def add(idx: int, l_val: float, r_val: float) -> None:
        if 0 <= idx < N_SAMPLES:
            left[idx] += l_val
            right[idx] += r_val

    # Chord progression: Fmaj7 -> Dm7 -> Bbmaj7 -> C6 (2 bars each = 4s per chord)
    chords = [
        (53, 57, 60, 64),  # Fmaj7
        (50, 53, 57, 60),  # Dm7
        (46, 50, 53, 57),  # Bbmaj7
        (48, 52, 55, 57),  # C6
    ]
    bass_notes = [41, 38, 34, 36]  # F2, D2, Bb1, C2
    arp_patterns = [
        [65, 69, 72, 76, 72, 69, 76, 79],
        [62, 65, 69, 72, 69, 65, 72, 74],
        [58, 62, 65, 69, 65, 62, 69, 72],
        [60, 64, 67, 72, 67, 64, 72, 74],
    ]

    # 1. Drums on 120 BPM beat grid
    total_beats = int(DURATION / BEAT)
    for b in range(total_beats):
        t0 = b * BEAT
        s0 = int(t0 * SR)
        bar_beat = b % 4
        # Slightly pulled back during intro hook (0-4s) and outro fade (68-72s)
        env_master = 0.65 if t0 < 4.0 else (max(0.15, (DURATION - t0) / 4.0) if t0 > 68.0 else 1.0)

        # Warm punchy kick on beats 0 and 2 (four-on-floor after 4s!)
        if bar_beat in (0, 2) or (t0 >= 10.0 and t0 < 64.0):
            kick_len = int(0.18 * SR)
            phase = 0.0
            for i in range(kick_len):
                dt = i / SR
                freq = 140.0 * math.exp(-dt * 28.0) + 46.0
                phase += 2.0 * math.pi * freq / SR
                amp = math.exp(-dt * 16.0) * 0.42 * env_master
                v = math.sin(phase) * amp
                add(s0 + i, v, v)

        # Crisp clap/snare on beats 1 and 3 after intro
        if t0 >= 4.0 and t0 < 68.0 and bar_beat in (1, 3):
            snare_len = int(0.13 * SR)
            for i in range(snare_len):
                dt = i / SR
                noise = (rng.random() * 2.0 - 1.0) * math.exp(-dt * 30.0)
                body = math.sin(2.0 * math.pi * 210.0 * dt) * math.exp(-dt * 38.0)
                v = (noise * 0.14 + body * 0.08) * env_master
                add(s0 + i, v * 0.96, v * 1.04)

        # Off-beat hi-hat shimmer (every eighth note)
        if t0 >= 4.0 and t0 < 68.0:
            for sub in (0, 1):
                hs = s0 + int(sub * (BEAT / 2.0) * SR)
                hat_len = int((0.035 if sub == 0 else 0.055) * SR)
                hat_gain = (0.045 if sub == 0 else 0.075) * env_master
                prev = 0.0
                for i in range(hat_len):
                    dt = i / SR
                    raw = rng.random() * 2.0 - 1.0
                    hp = raw - prev  # quick high-pass
                    prev = raw
                    v = hp * math.exp(-dt * 55.0) * hat_gain
                    add(hs + i, v * (0.85 if sub else 1.05), v * (1.05 if sub else 0.85))

    # 2. Bouncy bassline (eighth-note groove)
    total_eighths = int(DURATION / (BEAT / 2.0))
    for e in range(total_eighths):
        t0 = e * (BEAT / 2.0)
        if t0 < 4.0 or t0 >= 68.0:
            continue
        chord_idx = int(t0 // 4.0) % len(chords)
        step = e % 8
        if step in (1, 5):
            continue  # syncopated pocket
        note = bass_notes[chord_idx] + (12 if step in (3, 7) else 0)
        hz = midi_to_hz(note)
        s0 = int(t0 * SR)
        blen = int(0.22 * SR)
        fade = max(0.2, (DURATION - t0) / 4.0) if t0 > 64.0 else 1.0
        for i in range(blen):
            dt = i / SR
            env = math.sin(min(1.0, dt / 0.008) * math.pi / 2.0) * math.exp(-dt * 11.0)
            # Rounded square/sine blend for warm punchy bass
            osc = math.sin(2.0 * math.pi * hz * dt) * 0.75 + math.sin(4.0 * math.pi * hz * dt) * 0.25
            v = osc * env * 0.20 * fade
            add(s0 + i, v, v)

    # 3. Warm neo-studio chord pad (4s per chord)
    for c_start in range(0, int(DURATION), 4):
        chord_idx = (c_start // 4) % len(chords)
        notes = chords[chord_idx]
        s0 = int(c_start * SR)
        clen = int(4.0 * SR)
        for i in range(clen):
            t = c_start + i / SR
            dt = i / SR
            fade_out = max(0.0, (DURATION - t) / 4.0) if t > 68.0 else 1.0
            env = math.sin(min(1.0, dt / 0.12) * math.pi / 2.0) * (0.65 + 0.35 * math.exp(-dt * 0.8)) * fade_out
            # Subtle sidechain ducking on the beat
            beat_pos = (t % BEAT) / BEAT
            duck = 0.55 + 0.45 * min(1.0, beat_pos * 2.5)
            lv = 0.0
            rv = 0.0
            for j, m in enumerate(notes):
                hz = midi_to_hz(m)
                w = math.sin(2.0 * math.pi * hz * t)
                pan = 0.3 + 0.4 * (j / max(1, len(notes) - 1))
                lv += w * (1.0 - pan)
                rv += w * pan
            gain = 0.068 * env * duck
            add(s0 + i, lv * gain, rv * gain)

    # 4. Playful pluck arpeggio (peaks during conversation & demo scenes)
    for e in range(total_eighths):
        t0 = e * (BEAT / 2.0)
        if t0 >= 69.0:
            continue
        chord_idx = int(t0 // 4.0) % len(chords)
        note = arp_patterns[chord_idx][e % 8]
        hz = midi_to_hz(note)
        s0 = int(t0 * SR)
        plen = int(0.18 * SR)
        gain_mult = 0.055 if t0 < 4.0 else (0.085 if 18.0 <= t0 < 32.0 else 0.072)
        if t0 > 65.0:
            gain_mult *= max(0.1, (69.0 - t0) / 4.0)
        pan = 0.25 if e % 2 == 0 else 0.75
        for i in range(plen):
            dt = i / SR
            env = math.exp(-dt * 18.0) * min(1.0, dt / 0.004)
            osc = math.sin(2.0 * math.pi * hz * dt) * 0.75 + math.sin(6.0 * math.pi * hz * dt) * 0.25
            v = osc * env * gain_mult
            add(s0 + i, v * (1.0 - pan), v * pan)

    # 5. Subtle cut whooshes & harmonic accents on scene transitions
    for ct in CUT_TIMES[1:]:
        # Pre-cut micro riser (0.28s)
        rs0 = int((ct - 0.28) * SR)
        rlen = int(0.28 * SR)
        for i in range(rlen):
            frac = i / rlen
            noise = (rng.random() * 2.0 - 1.0) * (frac ** 2) * 0.075
            add(rs0 + i, noise * 0.9, noise * 1.1)
        # Soft bass thump accent at cut
        s0 = int(ct * SR)
        alen = int(0.25 * SR)
        hz = midi_to_hz(65)
        for i in range(alen):
            dt = i / SR
            v = math.sin(2.0 * math.pi * hz * dt) * math.exp(-dt * 16.0) * 0.09
            add(s0 + i, v, v)

    # 6. Realtime conversation UI message pop SFX (in F major!)
    pop_notes = [77, 81, 79, 84, 77, 81, 84]
    for pt, mn in zip(CONV_POPS, pop_notes):
        s0 = int(pt * SR)
        plen = int(0.09 * SR)
        hz = midi_to_hz(mn)
        for i in range(plen):
            dt = i / SR
            f = hz * (1.0 + 0.18 * math.exp(-dt * 45.0))
            v = math.sin(2.0 * math.pi * f * dt) * math.exp(-dt * 35.0) * 0.11
            add(s0 + i, v * 0.92, v * 1.08)

    # 7. Crisp sparkle chime when clicking "Verify"
    for offset, mn in ((0.0, 77), (0.07, 81), (0.14, 84), (0.21, 89)):
        s0 = int((VERIFY_CHIME + offset) * SR)
        clen = int(0.45 * SR)
        hz = midi_to_hz(mn)
        for i in range(clen):
            dt = i / SR
            v = math.sin(2.0 * math.pi * hz * dt) * math.exp(-dt * 8.0) * 0.10
            add(s0 + i, v, v)

    # Soft limiter + write stereo 16-bit WAV
    out_path = Path(__file__).resolve().parent / "soundtrack.wav"
    with wave.open(str(out_path), "wb") as wf:
        wf.setnchannels(2)
        wf.setsampwidth(2)
        wf.setframerate(SR)
        buf = bytearray()
        for i in range(N_SAMPLES):
            # Gentle tanh soft-clip for punchy loudness without harsh peaks
            lv = clamp(math.tanh(left[i] * 1.15) * 0.92)
            rv = clamp(math.tanh(right[i] * 1.15) * 0.92)
            buf += struct.pack("<hh", int(lv * 32767), int(rv * 32767))
        wf.writeframes(buf)

    print(f"Wrote {out_path} ({DURATION:.1f}s, {SR}Hz stereo)")


if __name__ == "__main__":
    main()
