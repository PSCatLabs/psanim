#!/usr/bin/env python3
"""Record the outlines of the letters in New Year's Eve's greetings.

The film needs a few dozen letters of faces that are not on every machine.
This wrote them, once, as PostScript paths: the "outlines" appendix at the end
of new-years-eve.ps. It is needed again only to change a greeting.

    pip install fonttools uharfbuzz skia-pathops
    python3 outlines.py FONTDIR > outlines.txt      # then paste it over the appendix

FONTDIR holds the font files named below, each in a folder of its own, as they
are in https://github.com/google/fonts under ofl/ (commit d50d12f1). None of
them is kept here. A letter is one *cluster*: what a reader calls a letter, so
a Thai consonant and the marks over it are one path, placed by HarfBuzz.
"""
import hashlib
import pathlib
import sys

import pathops
import uharfbuzz as hb
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont

# name in the film, folder/file, weight (variable faces), text (spaces are kept as gaps)
FACES = [
    ("latin", "fredoka/Fredoka[wdth,wght].ttf", {"wght": 600}, "Happy New Year!|¡Feliz Año Nuevo!|Bonne année !|0123456789:|until midnight day days"),
    ("korean", "jua/Jua-Regular.ttf", None, "새해 복 많이 받으세요"),
    ("japanese", "zenmarugothic/ZenMaruGothic-Bold.ttf", None, "あけましておめでとうございます"),
    ("chinese", "zenmarugothic/ZenMaruGothic-Bold.ttf", None, "新年快樂"),
    ("thai", "mali/Mali-Bold.ttf", None, "สวัสดีปีใหม่"),
]


def ps(path, k):
    """A path as PostScript, in thousandths of an em: m l q c h, defined beside the data."""
    out = []
    for verb, pts in path.segments:
        n = " ".join(f"{round(v * k)}" for p in pts for v in p)
        if verb == "qCurveTo":  # TrueType's implied points, made plain
            for i, p in enumerate(pts[:-1]):
                q = pts[i + 1] if i == len(pts) - 2 else [(p[0] + pts[i + 1][0]) / 2, (p[1] + pts[i + 1][1]) / 2]
                out.append(" ".join(f"{round(v * k)}" for v in (*p, *q)) + " q")
        else:
            out.append((n + " " if n else "") + {"moveTo": "m", "lineTo": "l", "curveTo": "c", "closePath": "h", "endPath": "h"}[verb])
    return " ".join(out)


def clusters(file, axes, text):
    """The clusters of text in order: (characters, advance, path), the spaces too."""
    font = hb.Font(hb.Face(hb.Blob.from_file_path(str(file))))
    tt = TTFont(file)
    if axes:
        font.set_variations(axes)
    glyphs = tt.getGlyphSet(location=axes or {})
    order = tt.getGlyphOrder()
    buf = hb.Buffer()
    buf.add_str(text)
    buf.guess_segment_properties()
    hb.shape(font, buf)
    starts = sorted({i.cluster for i in buf.glyph_infos})
    found = []
    for n, start in enumerate(starts):
        chars = text[start : starts[n + 1] if n + 1 < len(starts) else len(text)]
        path, x = pathops.Path(), 0
        for info, pos in zip(buf.glyph_infos, buf.glyph_positions):
            if info.cluster != start:
                continue
            if order[info.codepoint] == ".notdef":
                sys.exit(f"{file.name} has no glyph for {chars}")
            pen = path.getPen(glyphSet=glyphs)
            glyphs[order[info.codepoint]].draw(TransformPen(pen, (1, 0, 0, 1, x + pos.x_offset, pos.y_offset)))
            x += pos.x_advance
        path.simplify(fix_winding=True, keep_starting_points=True)  # no contour crosses another
        found.append((chars, x, path))
    return found, 1000 / tt["head"].unitsPerEm


def main():
    root = pathlib.Path(sys.argv[1])
    for name, file, axes, texts in FACES:
        where = root / file
        print(f"% {file}, sha256 {hashlib.sha256(where.read_bytes()).hexdigest()[:16]}" + (f", weight {axes['wght']}" if axes else ""))
        seen = {}
        for text in texts.split("|"):
            found, k = clusters(where, axes, text)
            for chars, advance, path in found:
                seen.setdefault(chars, (round(advance * k), ps(path, k)))
        print(f"/{name} <<")
        for chars, (advance, path) in seen.items():
            line = f"  ({chars}) [ {advance} {{"
            for word in path.split(" "):
                if len(line) + len(word) > 118:
                    print(line)
                    line = "   "
                line += " " + word
            print(line + " } ]")
        print(">> def")


main()
