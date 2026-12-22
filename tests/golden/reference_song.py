#!/usr/bin/env python3
"""The reference song for the tempo map (M6 piece 3, ADR-0011), worked out
on its own: exact fractions, no Backline code, added up one constant-tempo
stretch at a time. Writes reference_song.txt next to itself. The Rust and
C++ tests read that file; run this again only if the song itself changes.

The song, in quarter notes from its start:
  tempo  0: 120   16: 90   23: 140 ramping to 72.5 at 36   40.5: 200
  meter  bar 1: 4/4   bar 5: 7/8   bar 9: 3/4
A ramp is sixteen steps of constant tempo to a quarter note, each at the
ramp's tempo in the middle of the step, to single precision. A place is the nearest sample,
halves going up.
"""
from fractions import Fraction as F
from struct import pack, unpack
from pathlib import Path

TEMPOS = [(F(0), F(120), False), (F(16), F(90), False), (F(23), F(140), True),
          (F(36), F(145, 2), False), (F(81, 2), F(200), False)]
METERS = [(1, 4, 4), (5, 7, 8), (9, 3, 4)]
RATES = (48_000, 44_100)
LAST_BAR = 20


def single(x):
    return F(unpack("f", pack("f", float(x)))[0])


steps = []  # (from quarter, bpm)
for i, (at, bpm, ramp) in enumerate(TEMPOS):
    if not ramp:
        steps.append((at, bpm))
        continue
    end, to, _ = TEMPOS[i + 1]
    n = int((end - at) * 16)
    for k in range(n):
        steps.append((at + F(k, 16), single(bpm + (to - bpm) * F(2 * k + 1, 2 * n))))


def seconds(q):
    total = F(0)
    for i, (at, bpm) in enumerate(steps):
        end = steps[i + 1][0] if i + 1 < len(steps) else None
        if q <= at:
            break
        total += ((q if end is None else min(q, end)) - at) * 60 / bpm
    return total


def sample(q, rate):
    return (seconds(q) * rate + F(1, 2)).__floor__()


rows, beat_at = [], F(0)
for bar in range(1, LAST_BAR + 1):
    _, beats, unit = [m for m in METERS if m[0] <= bar][-1]
    for beat in range(1, beats + 1):
        rows.append((f"beat {bar}.{beat}", beat_at))
        beat_at += F(4, unit)
end = beat_at
# Places between beats: every sixteenth and every triplet eighth.
places = sorted({F(k, 4) for k in range(int(end * 4))} | {F(k, 3) for k in range(int(end * 3))})
rows += [("place", q) for q in places]

out = ["# Made by reference_song.py. what | ticks (960 a quarter) | sample at "
       + " | sample at ".join(map(str, RATES))]
for what, q in rows:
    ticks = q * 960
    assert ticks.denominator == 1
    out.append(" | ".join([what, str(ticks), *(str(sample(q, r)) for r in RATES)]))
Path(__file__).with_name("reference_song.txt").write_text("\n".join(out) + "\n", newline="\n")
