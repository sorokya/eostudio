#!/usr/bin/env python3
"""Turn bevel's pixel UI font into web fonts: every pixel becomes a square outline.

usage: python3 -I site/tools/webfont.py ../bevel/crates/bevel-fonts/fonts/bevel-xp-sans.bvf site/fonts

Reads the .bvf format of bevel/crates/bevel/src/text/font.rs and writes one TrueType file per
strike (ui-11.ttf, ui-11-bold.ttf, ui-22.ttf, ui-22-bold.ttf). Set at exactly 11 or 22 CSS
pixels (or a whole multiple), the letters land on the pixel grid and look as they do in the app.
The output has no timestamps: the same input gives the same bytes.
"""
import struct
import sys
from pathlib import Path

UNIT = 64  # font units per pixel
KEEP = [*range(0x20, 0x7F), *range(0xA0, 0x100), 0x2013, 0x2014, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2026]


def strikes(data):
    pos = 0

    def read(fmt):
        nonlocal pos
        values = struct.unpack_from("<" + fmt, data, pos)
        pos += struct.calcsize("<" + fmt)
        return values

    magic, version, count = read("4sBB")
    if magic != b"BVLF" or version != 2:
        raise SystemExit("expected a version 2 .bvf font")
    for _ in range(count):
        (name_len,) = read("H")
        pos += name_len
        points, height, ascent, bits, scale, weight, glyph_count = read("HHHBBHI")
        if bits != 1:
            raise SystemExit("expected a 1-bit font")
        glyphs = {}
        for _ in range(glyph_count):
            code, *glyph = read("IHhhHHI")
            glyphs[code] = glyph
        (size,) = read("I")
        bitmap = data[pos : pos + size]
        pos += size
        (kerns,) = read("I")
        pos += kerns * 10
        yield height, ascent, scale, weight, glyphs, bitmap


def outline(glyph, bitmap, ascent):
    """The glyph's pixels as clockwise rectangles, equal runs in following rows merged."""
    _, left, top, width, height, offset = glyph
    stride = (width + 7) // 8
    open_runs, done = {}, []
    for y in range(height + 1):
        runs = set()
        x = 0
        while y < height and x < width:
            if bitmap[offset + y * stride + x // 8] & (0x80 >> (x % 8)):
                start = x
                while x < width and bitmap[offset + y * stride + x // 8] & (0x80 >> (x % 8)):
                    x += 1
                runs.add((start, x))
            else:
                x += 1
        for run in [run for run in open_runs if run not in runs]:
            done.append((run[0], open_runs.pop(run), run[1], y))
        for run in runs:
            open_runs.setdefault(run, y)
    return sorted(
        ((left + x0) * UNIT, (ascent - top - y1) * UNIT, (left + x1) * UNIT, (ascent - top - y0) * UNIT)
        for x0, y0, x1, y1 in done
    )


def glyf(rects):
    if not rects:
        return b""
    box = (min(r[0] for r in rects), min(r[1] for r in rects), max(r[2] for r in rects), max(r[3] for r in rects))
    points = [p for x0, y0, x1, y1 in rects for p in ((x0, y0), (x0, y1), (x1, y1), (x1, y0))]
    out = struct.pack(">h4h", len(rects), *box)
    out += b"".join(struct.pack(">H", 4 * i + 3) for i in range(len(rects))) + b"\0\0"
    out += b"\x01" * len(points)
    for axis in (0, 1):
        last = 0
        for point in points:
            out += struct.pack(">h", point[axis] - last)
            last = point[axis]
    return out + b"\0" * (-len(out) % 4)


def truetype(family, height, ascent, weight, glyphs, bitmap, em):
    codes = [c for c in KEEP if c in glyphs]
    bold = weight >= 600
    box = [(em * UNIT // 2, [(UNIT, 0, (em // 2 - 1) * UNIT, ascent * UNIT // 2)])]  # .notdef
    drawn = box + [(glyphs[c][0] * UNIT, outline(glyphs[c], bitmap, ascent)) for c in codes]
    data, loca, hmtx = b"", [0], b""
    for advance, rects in drawn:
        hmtx += struct.pack(">Hh", advance, min((r[0] for r in rects), default=0))
        data += glyf(rects)
        loca.append(len(data))
    count, up, down = len(drawn), ascent * UNIT, (height - ascent) * UNIT
    every = [r for _, rects in drawn for r in rects]
    bounds = (min(r[0] for r in every), min(r[1] for r in every), max(r[2] for r in every), max(r[3] for r in every))

    groups = b"".join(struct.pack(">III", c, c, i + 1) for i, c in enumerate(codes))
    cmap12 = struct.pack(">HHIII", 12, 0, 16 + len(groups), 0, len(codes)) + groups
    cmap = struct.pack(">HHHHI", 0, 1, 3, 10, 12) + cmap12
    style = "Bold" if bold else "Regular"
    names = [(0, "Digitized data copyright (c) 2007, Google Corporation. Converted from bevel XP Sans."),
             (1, family), (2, style), (3, f"{family} {style}"), (4, f"{family} {style}"), (5, "Version 1.0"),
             (6, f"{family.replace(' ', '')}-{style}"), (13, "Apache License 2.0")]
    text, records = b"", b""
    for name_id, value in names:
        raw = value.encode("utf-16-be")
        records += struct.pack(">6H", 3, 1, 0x409, name_id, len(raw), len(text))
        text += raw
    tables = {
        b"OS/2": struct.pack(">HhHHH11h10s4I4sHHHhhhHH2I", 3, em * UNIT // 2, weight, 5, 0, *[0] * 11, b"\0" * 10,
                             1, 0, 0, 0, b"NONE", 0x20 if bold else 0x40, codes[0], codes[-1], up, -down, 0, up, down, 1, 0)
                + struct.pack(">hhHHH", 6 * UNIT, 8 * UNIT, 0, 32, 0),
        b"cmap": cmap,
        b"glyf": data,
        b"head": struct.pack(">IIIIHHqq4hHHhhh", 0x10000, 0x10000, 0, 0x5F0F3CF5, 3, em * UNIT, 0, 0, *bounds,
                             1 if bold else 0, em, 2, 1, 0),
        b"hhea": struct.pack(">I3hH11hH", 0x10000, up, -down, 0, max(a for a, _ in drawn), 0, 0, bounds[2], 1,
                             0, 0, 0, 0, 0, 0, 0, count),
        b"hmtx": hmtx,
        b"loca": struct.pack(f">{len(loca)}I", *loca),
        b"maxp": struct.pack(">IH13H", 0x10000, count, max(4 * len(r) for _, r in drawn), max(len(r) for _, r in drawn),
                             0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0),
        b"name": struct.pack(">HHH", 0, len(names), 6 + len(records)) + records + text,
        b"post": struct.pack(">IIhhIIIII", 0x30000, 0, -UNIT, UNIT, 0, 0, 0, 0, 0),
    }
    log = len(tables).bit_length() - 1
    header = struct.pack(">IHHHH", 0x10000, len(tables), 16 << log, log, 16 * len(tables) - (16 << log))
    offset, body = 12 + 16 * len(tables), b""
    for tag, table in sorted(tables.items()):
        padded = table + b"\0" * (-len(table) % 4)
        checksum = sum(struct.unpack(f">{len(padded) // 4}I", padded)) & 0xFFFFFFFF
        header += struct.pack(">4sIII", tag, checksum, offset + len(body), len(table))
        body += padded
    return header + body


def main():
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    out = Path(sys.argv[2])
    for height, ascent, scale, weight, glyphs, bitmap in strikes(Path(sys.argv[1]).read_bytes()):
        em = 11 * scale
        path = out / f"ui-{em}{'-bold' if weight >= 600 else ''}.ttf"
        path.write_bytes(truetype(f"EO Studio UI {em}", height, ascent, weight, glyphs, bitmap, em))
        print(path, path.stat().st_size)


main()
