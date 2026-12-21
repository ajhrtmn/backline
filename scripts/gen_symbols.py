#!/usr/bin/env python3
"""Draws crates/bl-webui/assets/symbols.ttf: the arrows, dots and stars the
GUI writes in its labels and Backline's three typefaces don't have. (A
browser finds such symbols in its own fonts; the desktop app has no others.)

Only the standard library. To add one: put its outline in GLYPHS (a sheet of
1000 to the em, y up, baseline at 0) and run this file.
"""
import math
import pathlib
import struct

EM, ASCENT, DESCENT = 1000, 950, -250
Y = 350  # the middle of a line of text


def circle(cx, cy, r, n=32):
    return [(cx + r * math.sin(2 * math.pi * i / n), cy + r * math.cos(2 * math.pi * i / n)) for i in range(n)]


def star(cx, cy, r):
    return [
        (cx + q * math.sin(math.pi * i / 5), cy + q * math.cos(math.pi * i / 5))
        for i in range(10)
        for q in [r if i % 2 == 0 else r * 0.42]
    ]


def box(x0, y0, x1, y1):
    return [(x0, y0), (x0, y1), (x1, y1), (x1, y0)]


def hole(outline):
    return outline[::-1]


def cross(cx, cy, r, w):
    pts = [(w, 0), (r, r - w), (r - w, r), (0, w), (w - r, r), (-r, r - w), (-w, 0), (-r, w - r), (w - r, -r), (0, -w), (r - w, -r), (r, w - r)]
    return [(cx + x, cy + y) for x, y in pts][::-1]


ARROW = [(60, Y - 35), (60, Y + 35), (560, Y + 35), (430, Y + 165), (480, Y + 215), (700, Y), (480, Y - 215), (430, Y - 165), (560, Y - 35)]
LEFT_RIGHT = [(60, Y), (280, Y + 215), (330, Y + 165), (200, Y + 35), (660, Y + 35), (530, Y + 165), (580, Y + 215), (800, Y),
              (580, Y - 215), (530, Y - 165), (660, Y - 35), (200, Y - 35), (330, Y - 165), (280, Y - 215)]

# character: (how far the next one is, outlines clockwise, holes the other way)
GLYPHS = {
    "→": (760, [ARROW]),
    "↔": (860, [LEFT_RIGHT]),
    "≤": (640, [[(80, Y + 50), (540, Y + 270), (540, Y + 190), (190, Y + 20), (540, Y - 150), (540, Y - 230), (80, Y - 10)], box(80, -10, 540, 60)]),
    "∷": (560, [circle(x, y, 70, 16) for x in (150, 410) for y in (Y - 130, Y + 130)]),
    "■": (640, [box(90, Y - 230, 550, Y + 230)]),
    "▁": (640, [box(20, -60, 620, 90)]),
    "▌": (640, [box(20, -60, 270, 760)]),
    "▐": (640, [box(370, -60, 620, 760)]),
    "▸": (520, [[(110, Y - 230), (110, Y + 230), (440, Y)]]),
    "▾": (640, [[(90, Y + 150), (550, Y + 150), (320, Y - 180)]]),
    "●": (640, [circle(320, Y, 230)]),
    "○": (640, [circle(320, Y, 230), hole(circle(320, Y, 165))]),
    "★": (760, [star(380, Y - 10, 350)]),
    "☆": (760, [star(380, Y - 10, 350), hole(star(380, Y - 10, 215))]),
    "♪": (560, [circle(190, 80, 130), [(250, 80), (250, 760), (320, 760), (480, 560), (480, 380), (430, 380), (410, 520), (320, 600), (320, 80)]]),
    "♭": (460, [box(80, 0, 135, 760), [(135, 330), (135, 400), (240, 450), (340, 420), (380, 330), (340, 200), (135, 0), (135, 80), (260, 210), (300, 320), (265, 375), (220, 385)]]),
    "♯": (560, [box(170, -60, 220, 700), box(340, 0, 390, 760),
               [(80, 170), (80, 250), (480, 340), (480, 260)], [(80, 420), (80, 500), (480, 590), (480, 510)]]),
    "✕": (680, [cross(340, Y, 240, 55)]),
}


def glyph(outlines):
    outlines = [[(round(x), round(y)) for x, y in o] for o in outlines]
    pts = [p for o in outlines for p in o]
    if not pts:
        return b"", (0, 0, 0, 0)
    xs, ys = [p[0] for p in pts], [p[1] for p in pts]
    bounds = (min(xs), min(ys), max(xs), max(ys))
    out = struct.pack(">h4h", len(outlines), *bounds)
    end = -1
    for o in outlines:
        end += len(o)
        out += struct.pack(">H", end)
    out += struct.pack(">H", 0) + b"\x01" * len(pts)  # no instructions; every point on the curve
    for axis in (0, 1):
        last = 0
        for p in pts:
            out += struct.pack(">h", p[axis] - last)
            last = p[axis]
    return out + b"\0" * (-len(out) % 4), bounds


def font():
    chars = sorted(GLYPHS)
    drawn = [(640, *glyph([box(80, 0, 560, 700), hole(box(140, 60, 500, 640))]))]
    drawn += [(GLYPHS[c][0], *glyph(GLYPHS[c][1])) for c in chars]
    n = len(drawn)
    glyf, loca = b"", [0]
    for _, data, _ in drawn:
        glyf += data
        loca.append(len(glyf))
    box_all = [f(b[k] for _, _, b in drawn) for k, f in enumerate((min, min, max, max))]
    widest = max(w for w, _, _ in drawn)
    points = max(sum(len(o) for o in GLYPHS[c][1]) for c in chars)

    # One segment per character, then the closing one.
    codes = [ord(c) for c in chars] + [0xFFFF]
    deltas = [(i + 1 - ord(c)) % 65536 for i, c in enumerate(chars)] + [1]
    seg = len(codes)
    power = int(math.log2(seg))
    sub = struct.pack(">HHHHHHH", 4, 16 + 8 * seg, 0, seg * 2, 2 ** (power + 1), power, 2 * seg - 2 ** (power + 1))
    row = lambda v: struct.pack(f">{len(v)}H", *v)
    sub += row(codes) + b"\0\0" + row(codes) + row(deltas) + row([0] * seg)

    names = {1: "Backline Symbols", 2: "Regular", 3: "Backline Symbols 1", 4: "Backline Symbols", 5: "Version 1.0", 6: "BacklineSymbols"}
    text, records = b"", b""
    for k, v in names.items():
        raw = v.encode("utf-16-be")
        records += struct.pack(">6H", 3, 1, 0x409, k, len(raw), len(text))
        text += raw

    tables = {
        b"OS/2": struct.pack(">HhHHH11h10s4I4sHHHhhhHHIIhhHHH", 4, 640, 400, 5, 0, 650, 600, 0, 75, 650, 600, 0, 350, 50, 300, 0,
                             b"\0" * 10, 0, 0, 0, 0, b"BKLN", 0x40, codes[0], codes[-2], ASCENT, DESCENT, 0, ASCENT, -DESCENT, 1, 0, 500, 700, 0, 32, 1),
        b"cmap": struct.pack(">HHHHI", 0, 1, 3, 1, 12) + sub,
        b"glyf": glyf,
        b"head": struct.pack(">IIIIHHqqhhhhHHhhh", 0x10000, 0x10000, 0, 0x5F0F3CF5, 3, EM, 0, 0, *box_all, 0, 8, 2, 1, 0),
        b"hhea": struct.pack(">IhhhHhhhhhhhhhhhH", 0x10000, ASCENT, DESCENT, 0, widest, 0, 0, box_all[2], 1, 0, 0, 0, 0, 0, 0, 0, n),
        b"hmtx": b"".join(struct.pack(">Hh", w, b[0]) for w, _, b in drawn),
        b"loca": struct.pack(f">{n + 1}I", *loca),
        b"maxp": struct.pack(">I14H", 0x10000, n, points, 2, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0),
        b"name": struct.pack(">HHH", 0, len(names), 6 + 12 * len(names)) + records + text,
        b"post": struct.pack(">IIhhIIIII", 0x30000, 0, -100, 50, 0, 0, 0, 0, 0),
    }

    def total(data):
        data += b"\0" * (-len(data) % 4)
        return sum(struct.unpack(f">{len(data) // 4}I", data)) % 2**32

    k = len(tables)
    power = int(math.log2(k))
    head = struct.pack(">IHHHH", 0x10000, k, 2**power * 16, power, k * 16 - 2**power * 16)
    at, directory, body = 12 + 16 * k, b"", b""
    where = 0
    for tag, data in sorted(tables.items()):
        if tag == b"head":
            where = at + len(body) + 8
        directory += struct.pack(">4sIII", tag, total(data), at + len(body), len(data))
        body += data + b"\0" * (-len(data) % 4)
    whole = bytearray(head + directory + body)
    struct.pack_into(">I", whole, where, (0xB1B0AFBA - total(bytes(whole))) % 2**32)
    return bytes(whole)


if __name__ == "__main__":
    out = pathlib.Path(__file__).resolve().parent.parent / "crates/bl-webui/assets/symbols.ttf"
    out.parent.mkdir(exist_ok=True)
    out.write_bytes(font())
    print(f"{out}: {len(GLYPHS)} symbols, {out.stat().st_size} bytes")
