#!/usr/bin/env python3
"""Compare two directories of PNG frames, frame by frame (standard library only).

    compare_frames.py OLD_DIR NEW_DIR [--decode-limit N] [--diff-dir DIR]

Prints one tab-separated line:
    frames  frames_differing  pixels_differing  max_channel_difference  first_differing_frames

A frame is "differing" when its pixels differ, or when only one directory has it.
A pixel differs when any channel does; the largest difference is over every channel of
every pixel of every frame. Byte-identical files are not decoded. Reads 8-bit,
non-interlaced PNGs, which is what psanim writes; anything else exits 2.

--decode-limit N  once N frames are found to differ (N at least 1), stop decoding: a fully
                  differing 1080x1920 frame takes about half a second. Every later frame whose
                  bytes differ is counted as differing without being decoded (a frame whose
                  bytes differ but whose pixels do not does not count towards N); the pixel
                  count and the largest difference are of the decoded frames only, and the
                  last field says so.
--diff-dir DIR    write a picture of each of the first three differing frames (those the last
                  field names, when decoded and the same size) to DIR/FRAME.png: the new frame
                  at a third of its brightness, and each differing pixel from yellow (a
                  difference of 1) to red (55 or more). Past --decode-limit the last field can
                  name a frame that differs in bytes only.
"""

import os
import struct
import sys
import zlib
from itertools import accumulate

SPP = {0: 1, 2: 3, 4: 2, 6: 4}  # samples per pixel by PNG colour type


def read_png(path):
    data = open(path, "rb").read()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        sys.exit(f"{path}: not a PNG")
    pos, idat, head = 8, [], None
    while pos < len(data):
        n, kind = struct.unpack(">I4s", data[pos:pos + 8])
        body = data[pos + 8:pos + 8 + n]
        pos += 12 + n
        if kind == b"IHDR":
            head = struct.unpack(">IIBBBBB", body)
        elif kind == b"IDAT":
            idat.append(body)
        elif kind in (b"tRNS", b"PLTE"):
            print(f"{path}: unsupported PNG ({kind.decode()} chunk)", file=sys.stderr)
            sys.exit(2)
    w, h, depth, ctype, _, _, interlace = head
    if depth != 8 or ctype not in SPP or interlace:
        print(f"{path}: unsupported PNG (depth {depth}, colour type {ctype}, interlace {interlace})", file=sys.stderr)
        sys.exit(2)
    return w, h, SPP[ctype], zlib.decompress(b"".join(idat))


def unfilter(ftype, row, prev, bpp):
    """One scanline's pixels, from its filtered bytes and the previous scanline's pixels."""
    out = bytearray(row)
    n = len(out)
    if ftype == 0:
        return out
    if ftype == 2:
        # Every byte plus the one above, mod 256, as one big-integer add with the carries masked off.
        lo, hi = int.from_bytes(b"\x7f" * n, "big"), int.from_bytes(b"\x80" * n, "big")
        x, y = int.from_bytes(out, "big"), int.from_bytes(prev, "big")
        return bytearray((((x & lo) + (y & lo)) ^ ((x ^ y) & hi)).to_bytes(n, "big"))
    elif ftype == 1:
        for c in range(bpp):
            out[c::bpp] = bytes(accumulate(out[c::bpp], lambda a, b: (a + b) & 255))
    elif ftype == 3:
        for i in range(n):
            left = out[i - bpp] if i >= bpp else 0
            out[i] = (out[i] + ((left + prev[i]) >> 1)) & 255
    elif ftype == 4:
        for i in range(n):
            a = out[i - bpp] if i >= bpp else 0
            b = prev[i]
            c = prev[i - bpp] if i >= bpp else 0
            p = a + b - c
            pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
            pred = a if pa <= pb and pa <= pc else (b if pb <= pc else c)
            out[i] = (out[i] + pred) & 255
    else:
        sys.exit(f"bad PNG filter type {ftype}")
    return out


def compare(pa, pb, keep=False):
    """(pixels differing, largest channel difference, rows) of two PNG files; rows is
    (width, samples per pixel, old rows, new rows) when keep is set, else None."""
    wa, ha, bpp, ra = read_png(pa)
    wb, hb, bpb, rb = read_png(pb)
    if (wa, ha, bpp) != (wb, hb, bpb):
        return None  # a different size or format: the whole frame differs
    if ra == rb:
        return 0, 0, None
    stride = wa * bpp + 1
    zero = bytearray(wa * bpp)
    pa_row = pb_row = zero
    pixels = biggest = 0
    rows_a, rows_b = [], []
    for y in range(ha):
        fa, fb = ra[y * stride:(y + 1) * stride], rb[y * stride:(y + 1) * stride]
        if fa == fb and pa_row == pb_row:
            # The same bytes over the same row above: the same pixels, decoded once.
            pa_row = pb_row = unfilter(fa[0], fa[1:], pa_row, bpp)
        else:
            pa_row = unfilter(fa[0], fa[1:], pa_row, bpp)
            pb_row = unfilter(fb[0], fb[1:], pb_row, bpp)
        if keep:
            rows_a.append(pa_row)
            rows_b.append(pb_row)
        if pa_row == pb_row:
            continue
        for x in range(0, len(pa_row), bpp):
            ca, cb = pa_row[x:x + bpp], pb_row[x:x + bpp]
            if ca != cb:
                pixels += 1
                biggest = max(biggest, max(map(abs, map(int.__sub__, ca, cb))))
    return pixels, biggest, ((wa, bpp, rows_a, rows_b) if keep else None)


def write_diff(path, rows):
    """A picture of where two frames differ (see --diff-dir), as an 8-bit RGB PNG."""
    w, bpp, rows_a, rows_b = rows
    dim = bytes(range(256)).translate(bytes(v // 3 for v in range(256)))
    chans = (0, 1, 2) if bpp >= 3 else (0, 0, 0)
    raw = bytearray()
    for a, b in zip(rows_a, rows_b):
        out = bytearray(w * 3)
        for i, c in enumerate(chans):
            out[i::3] = bytes(b[c::bpp]).translate(dim)
        if a != b:
            for x in range(w):
                ca, cb = a[x * bpp:(x + 1) * bpp], b[x * bpp:(x + 1) * bpp]
                if ca != cb:
                    d = max(map(abs, map(int.__sub__, ca, cb)))
                    out[x * 3:x * 3 + 3] = bytes((255, max(0, 220 - 4 * d), 0))
        raw += b"\0" + out

    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))
    head = struct.pack(">IIBBBBB", w, len(rows_b), 8, 2, 0, 0, 0)
    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(bytes(raw), 6))
                + chunk(b"IEND", b""))


def main():
    args, limit, diff_dir = sys.argv[1:], None, None
    while len(args) > 2 and args[-2] in ("--decode-limit", "--diff-dir"):
        if args[-2] == "--decode-limit":
            limit = int(args[-1])
        else:
            diff_dir = args[-1]
        args = args[:-2]
    if len(args) != 2 or args[0].startswith("-") or (limit is not None and limit < 1):
        sys.exit(__doc__)
    old, new = args
    names_old = {f for f in os.listdir(old) if f.endswith(".png")}
    names_new = {f for f in os.listdir(new) if f.endswith(".png")}
    names = sorted(names_old | names_new)
    differing, pixels, biggest, first = 0, 0, 0, []
    found = undecoded = 0
    for name in names:
        result, decoded = None, False
        if name in names_old and name in names_new:
            a, b = os.path.join(old, name), os.path.join(new, name)
            if open(a, "rb").read() == open(b, "rb").read():
                continue
            if limit is not None and found >= limit:
                undecoded += 1
            else:
                decoded = True
                keep = diff_dir is not None and len(first) < 3
                result = compare(a, b, keep)
                if result and result[:2] == (0, 0):
                    continue
                if result and result[2]:
                    os.makedirs(diff_dir, exist_ok=True)
                    write_diff(os.path.join(diff_dir, name), result[2])
        differing += 1
        if decoded:
            found += 1  # decoded and found to differ
        if result:
            pixels += result[0]
            biggest = max(biggest, result[1])
        if len(first) < 3:
            first.append(name.rsplit(".", 1)[0])
    note = ""
    if undecoded:
        note = (f" (pixels of the first {found} frames that differ;"
                f" {undecoded} more differ in bytes, not decoded)")
    print(f"{len(names)}\t{differing}\t{pixels}\t{biggest}\t{' '.join(first)}{note}")

main()
