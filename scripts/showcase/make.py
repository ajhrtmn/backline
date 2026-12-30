#!/usr/bin/env python3
"""The song in Backline's pictures (scripts/showcase.sh): its sounds, all
made here from nothing, the commands that build it, and a few loops for the
sound library. Plain Python, no packages.

  make.py <folder>   writes <folder>/sounds, /loops, /input.wav, /loud.wav, song.txt
"""
import array, math, os, random, sys, wave
from multiprocessing import Pool

RATE, BPM = 48000, 96
BEAT = 60 / BPM
BAR = 4 * BEAT
OUT = sys.argv[1] if len(sys.argv) > 1 else "."

# (name, first bar, bars)
SECTIONS = [("Intro", 1, 4), ("Verse 1", 5, 8), ("Chorus 1", 13, 8), ("Verse 2", 21, 8), ("Chorus 2", 29, 8), ("Outro", 37, 4)]
# A minor: Am F C G, a bar each.
ROOTS = [45, 41, 48, 43]
CHORDS = [(57, 60, 64), (57, 60, 65), (55, 60, 64), (55, 59, 62)]
TUNE = [69, 72, 71, 69, 67, 64, 65, 67, 69, 72, 74, 72, 71, 67, 69, 64]


def hz(note):
    return 440 * 2 ** ((note - 69) / 12)


def write(path, x, peak=0.7):
    """One channel, or two as a pair of lists."""
    lanes = x if isinstance(x, tuple) else (x,)
    x = [v for frame in zip(*lanes) for v in frame]
    top = max(1e-9, max(max(x), -min(x)))
    k = 32767 * peak / top
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with wave.open(path, "wb") as w:
        w.setnchannels(len(lanes))
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(array.array("h", [int(v * k) for v in x]).tobytes())


def add(x, hit, at, gain=1.0):
    i = int(at * RATE)
    for v in hit:
        if i >= len(x):
            return
        x[i] += v * gain
        i += 1


def kick():
    out, ph = [], 0.0
    for i in range(int(0.32 * RATE)):
        t = i / RATE
        ph += (48 + 130 * math.exp(-t * 38)) / RATE
        out.append(math.sin(6.2832 * ph) * math.exp(-t * 11) + (0.4 * (1 - i / 200) if i < 200 else 0))
    return out


def noise(r, seconds, fall, bright, tone=0, body=0.0):
    out, low = [], 0.0
    for i in range(int(seconds * RATE)):
        t = i / RATE
        n = r.uniform(-1, 1)
        low += (n - low) * (1 - bright)
        out.append((n - low) * math.exp(-t * fall) + body * math.sin(6.2832 * tone * t) * math.exp(-t * 22))
    return out


def pluck(r, note, seconds, dark=0.5):
    """A string: noise going round a loop that dulls it."""
    n = int(RATE / hz(note))
    loop = [r.uniform(-1, 1) for _ in range(n)]
    out, last = [], 0.0
    fade = int(0.02 * RATE)
    total = int(seconds * RATE)
    for i in range(total):
        k = i % n
        v = loop[k]
        loop[k] = 0.4985 * (v + last) if dark else v
        last = v
        out.append(v * min(1.0, (total - i) / fade))
    return out


def voice(r, note, seconds, soft=1.0):
    """Something sung: a few harmonics, vibrato, a breath in and out."""
    out, ph, f = [], 0.0, hz(note)
    total = int(seconds * RATE)
    h = [(1, 1.0), (2, 0.7 * soft), (3, 0.45 * soft), (4, 0.3), (6, 0.16 * soft)]
    wob = r.uniform(5.0, 5.8)
    for i in range(total):
        t = i / RATE
        ph += f * (1 + 0.006 * min(1, t * 3) * math.sin(6.2832 * wob * t)) / RATE
        env = min(1, t / 0.05) * min(1, (seconds - t) / 0.12) * (0.72 + 0.28 * math.sin(3.1416 * t / seconds))
        p = 6.2832 * ph
        out.append(env * (sum(a * math.sin(k * p) for k, a in h) + r.uniform(-0.05, 0.05)))
    return out


def bass_note(note, seconds):
    out, f = [], hz(note)
    for i in range(int(seconds * RATE)):
        t = i / RATE
        p = 6.2832 * f * t
        out.append((math.sin(p) + 0.45 * math.sin(2 * p) + 0.2 * math.sin(3 * p)) * min(1, t * 300) * math.exp(-t * 2.2) * min(1, (seconds - t) * 60))
    return out


def drums(part, name, bars, r):
    x = [0.0] * int(bars * BAR * RATE)
    big = "Chorus" in name
    if part == "Kick":
        hit = kick()
        for b in range(bars):
            for at in ([0, 1.5, 2, 3.5] if big else [0, 2.5] if b % 2 else [0, 2]):
                add(x, hit, (b * 4 + at) * BEAT, r.uniform(0.85, 1))
    elif part == "Snare":
        hits = [noise(r, 0.22, 17, 0.55, 190, 0.8) for _ in range(3)]
        for b in range(bars):
            for at in (1, 3):
                add(x, r.choice(hits), (b * 4 + at) * BEAT, r.uniform(0.85, 1))
            if b % 4 == 3:
                for k in range(3):
                    add(x, r.choice(hits), (b * 4 + 3.25 + k / 4) * BEAT, 0.35 + 0.15 * k)
    elif part == "Hats":
        shut, wide = noise(r, 0.06, 70, 0.9), noise(r, 0.3, 12, 0.9)
        for b in range(bars):
            for k in range(8 if not big else 16):
                step = 0.5 if not big else 0.25
                add(x, wide if k == (7 if not big else 14) else shut, (b * 4 + k * step) * BEAT, 1 if k % 2 == 0 else r.uniform(0.4, 0.6))
    else:  # Overheads
        ride, crash, k, s = noise(r, 0.5, 7, 0.88), noise(r, 2.4, 1.7, 0.8), kick(), noise(r, 0.25, 14, 0.5, 190, 0.6)
        add(x, crash, 0, 1.1)
        for b in range(bars):
            if b == 4:
                add(x, crash, b * BAR, 0.8)
            for q in range(4):
                add(x, ride, (b * 4 + q) * BEAT, r.uniform(0.25, 0.35))
            add(x, k, b * BAR, 0.3)
            for at in (1, 3):
                add(x, s, (b * 4 + at) * BEAT, 0.45)
        # The other microphone: later, and further from the crash.
        far = [0.0] * len(x)
        add(far, x, 0.0007, 0.7)
        add(far, ride, 0.0, 0.5)
        return (x, far)
    return x


def bass(name, bars, r):
    x = [0.0] * int(bars * BAR * RATE)
    for b in range(bars):
        root = ROOTS[b % 4] - 12
        steps = [(0, 0.9), (1, 0.45), (1.5, 0.45), (2, 0.9), (3, 0.45), (3.5, 0.45)] if "Chorus" in name else [(0, 1.8), (2.5, 0.45), (3, 0.9)]
        for at, n in steps:
            add(x, bass_note(root + (12 if at == 3.5 else 0), n * BEAT), (b * 4 + at) * BEAT, r.uniform(0.8, 1))
    return x


def guitar(name, bars, side, r):
    x = [0.0] * int(bars * BAR * RATE)
    for b in range(bars):
        chord = CHORDS[b % 4]
        if "Chorus" in name:
            for k in range(8):
                for j, n in enumerate(chord):
                    add(x, pluck(r, n - 12 * (side == 0), 0.45 * BEAT), (b * 4 + k / 2) * BEAT + 0.008 * j, r.uniform(0.6, 1))
        else:
            for k in range(8):
                add(x, pluck(r, chord[(k + side) % 3] + 12 * (k % 4 == 3), 1.2 * BEAT), (b * 4 + k / 2) * BEAT, r.uniform(0.6, 1))
    return x


def sung(name, bars, shift=0, gaps=0.15, soft=1.0, r=None):
    x = [0.0] * int(bars * BAR * RATE)
    t, k = 0.0, (0 if "Verse" in name else 8)
    end = bars * 4
    while t < end - 1:
        # A phrase of two bars, then a breath.
        phrase = 0.0
        while phrase < 6.5 and t + phrase < end - 0.5:
            n = r.choice([0.5, 0.5, 1, 1, 1.5]) if "Verse" in name else r.choice([1, 1, 1.5, 2])
            n = min(n, end - t - phrase)
            add(x, voice(r, TUNE[k % 16] + shift, max(0.15, (n - gaps) * BEAT), soft), (t + phrase) * BEAT, r.uniform(0.65, 1))
            phrase += n
            k += 1
        t += 8
    return x


def make(job):
    where, kind, args, seed = job
    r = random.Random(seed)
    write(os.path.join(OUT, where), {"drums": drums, "bass": bass, "guitar": guitar, "sung": sung}[kind](*args, r=r) if kind != "loop" else loop(*args, r=r))


def loop(kind, r):
    two = int(2 * BAR * RATE)
    if kind in ("Kick", "Snare", "Hats"):
        return drums(kind, "Chorus", 2, r)
    if kind == "beat":
        parts = [drums(k, "Verse", 2, r) for k in ("Kick", "Snare", "Hats")]
        return [a + 0.7 * b + 0.3 * c for a, b, c in zip(*parts)]
    if kind == "bass":
        return bass("Chorus", 2, r)
    if kind == "keys":
        x = [0.0] * two
        for b in range(2):
            for q in range(4):
                for n in CHORDS[b]:
                    add(x, pluck(r, n + 12, BEAT * 1.4), (b * 4 + q) * BEAT, 0.8 - 0.1 * q)
        return x
    if kind == "voice":
        return sung("Chorus", 2, r=r)
    return noise(r, 1.2, 4, 0.8) if kind == "crash" else kick()


LOOPS = [
    ("Drums/Dusty Pocket_96", "beat"), ("Drums/Brushed Backbeat_96", "Snare"), ("Drums/Open Road Hats_96", "Hats"),
    ("Drums/Cellar Kick_96", "Kick"), ("Bass/Low Tide_96_Am", "bass"), ("Keys/Paper Lanterns_96_Am", "keys"),
    ("Voices/Harbour Choir_96_Am", "voice"), ("One-shots/Soft Kick", "hit"), ("One-shots/Long Crash", "crash"),
]


def main():
    jobs, song = [], ["song.title \"Northern Lights\"", f"song.tempo {BPM}", "song.key \"A minor\""]
    tree = [
        ("stack", "Drums", None), ("audio", "Kick", "Drums"), ("audio", "Snare", "Drums"), ("audio", "Hats", "Drums"), ("audio", "Overheads", "Drums"),
        ("audio", "Bass", None),
        ("stack", "Guitars", None), ("audio", "Gtr Left", "Guitars"), ("audio", "Gtr Right", "Guitars"),
        ("instrument", "Piano", None), ("instrument", "Pad", None),
        ("stack", "Vocals", None), ("audio", "Lead Vox", "Vocals"), ("audio", "Double", "Vocals"), ("audio", "Harmony", "Vocals"),
        ("aux", "Plate", None), ("aux", "Echo", None),
    ]
    for kind, name, parent in tree:
        song.append(f'track.add {kind} "{name}"' + (f' --in "{parent}"' if parent else ""))
    song += ["instrument.set Piano keys", "instrument.set Pad synth"]

    def clip(track, section, kind, args, take=1):
        name, first, bars = section
        file = f"sounds/{track} - {name}.wav" if take == 1 else f"sounds/{track} - {name} take {take:02}.wav"
        jobs.append((file, kind, args, len(jobs) + 7))
        song.append(f'audio.import "{track}" "{os.path.abspath(os.path.join(OUT, file))}" --at {(first - 1) * BAR}s')

    for s in SECTIONS:
        name, first, bars = s
        chorus, verse = "Chorus" in name, "Verse" in name
        if verse or chorus:
            for part in ("Kick", "Snare", "Hats", "Overheads"):
                clip(part, s, "drums", (part, name, bars))
            clip("Bass", s, "bass", (name, bars))
            clip("Lead Vox", s, "sung", (name, bars), take=3 if chorus else 5)
        if chorus:
            clip("Double", s, "sung", (name, bars, 0, 0.25, 0.8))
            clip("Harmony", s, "sung", (name, bars, 4, 0.3, 0.5))
        if name == "Intro":
            clip("Hats", s, "drums", ("Hats", name, bars))
        clip("Gtr Left", s, "guitar", (name, bars), 1) if name != "Outro" else None
        if chorus or name in ("Verse 2", "Outro"):
            clip("Gtr Right", s, "guitar", (name, bars), 1)
        # Piano and pad are played by Backline's own instruments.
        for track in ("Piano", "Pad"):
            if track == "Pad" and not chorus and name != "Outro":
                continue
            song.append(f"clip.new {track} {(first - 1) * BAR}s {bars * BAR}s")
            n = sum(1 for l in song if l.startswith(f"clip.new {track} "))
            r = random.Random(n)
            for b in range(bars):
                c = CHORDS[b % 4]
                if track == "Pad":
                    notes = [(p + 12, b * 4, 3.9) for p in c]
                else:
                    notes = [(ROOTS[b % 4], b * 4, 3.5)]
                    notes += [(p + 12 * (k >= 3), b * 4 + k / 2, 0.9) for k, p in enumerate((*c, *c, c[1], c[2]))]
                    if chorus:
                        notes.append((TUNE[b % 16] + 12, b * 4 + 1.5, 1.4))
                for p, at, long in notes:
                    pitch = "C C# D D# E F F# G G# A A# B".split()[p % 12] + str(p // 12 - 1)
                    song.append(f"note.add {track}#{n} {pitch} {at:g} {long:g} --vel {r.randint(62, 112)}")

    levels = {"Kick": -11, "Snare": -13, "Hats": -21, "Overheads": -18, "Bass": -11, "Gtr Left": -14, "Gtr Right": -14, "Piano": -9, "Pad": -16,
              "Lead Vox": -8, "Double": -17, "Harmony": -16, "Plate": -8, "Echo": -10, "Drums": -3, "Vocals": -1}
    song += [f'fader.set "{t}" {db}' for t, db in levels.items()]
    song += [f'pan.set "{t}" {p}' for t, p in [("Hats", "R20"), ("Gtr Left", "L70"), ("Gtr Right", "R70"), ("Piano", "L15"), ("Double", "L30"), ("Harmony", "R35")]]
    inserts = [("master", "limiter"), ("Plate", "reverb"), ("Echo", "delay"), ("Kick", "eq"), ("Kick", "compressor"), ("Snare", "gate"), ("Snare", "compressor"), ("Bass", "eq"), ("Bass", "compressor"),
               ("Gtr Left", "eq"), ("Gtr Right", "eq"), ("Drums", "compressor"), ("Lead Vox", "eq"), ("Lead Vox", "compressor"), ("Lead Vox", "limiter"),
               ("Double", "eq"), ("Harmony", "eq"), ("Vocals", "compressor"), ("Piano", "eq"), ("Pad", "chorus")]
    song += [f'insert.add "{t}" {k}' for t, k in inserts]
    song += [f'send.set "{t}" {b} {db}' for t, b, db in [("Snare", "Plate", -18), ("Lead Vox", "Plate", -14), ("Lead Vox", "Echo", -20), ("Harmony", "Plate", -12), ("Piano", "Plate", -20), ("Gtr Right", "Echo", -22)]]
    song += [f'track.input "{t}" {i}' for i, t in enumerate(("Kick", "Snare"), 1)] + ["track.input Overheads 1-2"]
    for name, kind in LOOPS:
        jobs.append((f"loops/{name}.wav", "loop", (kind,), len(jobs) + 7))
    jobs.append(("input.wav", "sung", ("Chorus", 8), 99))
    with Pool(4) as pool:
        # guitar's last argument is its side; the rest take theirs in order.
        fixed = [(w, k, (*a, 0 if "Left" in w else 1) if k == "guitar" else a, s) for w, k, a, s in jobs]
        pool.map(make, fixed, chunksize=1)
    # Turned up until it clips, for what Backline says then.
    with wave.open(os.path.join(OUT, "loud.wav"), "wb") as w:
        w.setparams((1, 2, RATE, 0, "NONE", ""))
        w.writeframes(array.array("h", (int(32767 * max(-1, min(1, 2 * math.sin(i * 0.02) * (i // 24000 % 2)))) for i in range(RATE * 10))).tobytes())
    with open(os.path.join(OUT, "song.txt"), "w") as f:
        f.write("\n".join(song) + "\n")


if __name__ == "__main__":
    main()
