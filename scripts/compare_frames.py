#!/usr/bin/env python3
"""Compare two directories of PNG frames, frame by frame (standard library only).

    compare_frames.py OLD_DIR NEW_DIR

Prints one tab-separated line:
    frames  frames_differing  pixels_differing  max_channel_difference  first_differing_frames

A frame is "differing" when its pixels differ, or when only one directory has it.
A pixel differs when any channel does; the largest difference is over every channel of
every pixel of every frame. Byte-identical files are not decoded. Reads 8-bit,
non-interlaced PNGs, which is what psanim writes; anything else exits 2.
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


def compare(pa, pb):
    """(pixels differing, largest channel difference) of two PNG files."""
    wa, ha, bpp, ra = read_png(pa)
    wb, hb, bpb, rb = read_png(pb)
    if (wa, ha, bpp) != (wb, hb, bpb):
        return None  # a different size or format: the whole frame differs
    if ra == rb:
        return 0, 0
    stride = wa * bpp + 1
    zero = bytearray(wa * bpp)
    pa_row = pb_row = zero
    pixels = biggest = 0
    for y in range(ha):
        fa, fb = ra[y * stride:(y + 1) * stride], rb[y * stride:(y + 1) * stride]
        if fa == fb and pa_row == pb_row:
            # The same bytes over the same row above: the same pixels, decoded once.
            pa_row = pb_row = unfilter(fa[0], fa[1:], pa_row, bpp)
            continue
        pa_row = unfilter(fa[0], fa[1:], pa_row, bpp)
        pb_row = unfilter(fb[0], fb[1:], pb_row, bpp)
        if pa_row == pb_row:
            continue
        for x in range(0, len(pa_row), bpp):
            ca, cb = pa_row[x:x + bpp], pb_row[x:x + bpp]
            if ca != cb:
                pixels += 1
                biggest = max(biggest, max(map(abs, map(int.__sub__, ca, cb))))
    return pixels, biggest


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    old, new = sys.argv[1:]
    names_old = {f for f in os.listdir(old) if f.endswith(".png")}
    names_new = {f for f in os.listdir(new) if f.endswith(".png")}
    names = sorted(names_old | names_new)
    differing, pixels, biggest, first = 0, 0, 0, []
    for name in names:
        result = None
        if name in names_old and name in names_new:
            a, b = os.path.join(old, name), os.path.join(new, name)
            if open(a, "rb").read() == open(b, "rb").read():
                continue
            result = compare(a, b)
            if result == (0, 0):
                continue
        differing += 1
        if result:
            pixels += result[0]
            biggest = max(biggest, result[1])
        if len(first) < 3:
            first.append(name.rsplit(".", 1)[0])
    print(f"{len(names)}\t{differing}\t{pixels}\t{biggest}\t{' '.join(first)}")


main()
