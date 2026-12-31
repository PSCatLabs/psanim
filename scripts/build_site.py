#!/usr/bin/env python3
"""Build the documentation and gallery site into site/.

    scripts/build_gallery.sh        # renders the films the gallery page embeds (slow; once)
    scripts/build_wasm.sh           # the engine for the live player (once)
    scripts/build_site.py           # this: fast, rerun after editing docs
    python3 -m http.server -d site 8000

Standard library only. The site is static files: deploy the directory.

Sources of truth, none duplicated here:
  docs/*.md and skills/psanim/references/*.md   prose (rendered as written)
  crates/psanim/src/api.rs via `psanim api --json`   the reference
  gallery/*/                                      pieces: source, README, rendered outputs
  scripts/site/*.svg.html                        diagrams
"""
import hashlib
import html
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SITE = ROOT / "site"
PSANIM = ROOT / "target/release/psanim"

def in_ci():
    """Whether this is a CI run (GitHub sets both), whose site may be published."""
    return any(os.environ.get(v, "").lower() not in ("", "0", "false") for v in ("CI", "GITHUB_ACTIONS"))

NO_FILM = "the page says the film was not rendered"

def draw(what, args, out, without):
    """Run `psanim ARGS -q -o OUT`, one picture or film of a page. What it
    printed, or None if it failed. In CI a failure stops the build with
    psanim's error, so a page without it is never deployed (#711, #806).
    Elsewhere the build goes on, says so and says what is missing (`without`),
    and an OUT left by an earlier build is removed, not shown as today's."""
    done = subprocess.run([str(PSANIM), *map(str, args), "-q", "-o", str(out)], capture_output=True, text=True)
    if done.returncode == 0:
        return done.stdout
    why = (done.stderr.strip() or done.stdout.strip())[:2000]   # with --json the error is on stdout
    if in_ci():
        sys.exit(f"{what} did not render: `psanim {args[0]}` exited {done.returncode}\n{why}")
    out.unlink(missing_ok=True)
    print(f"  ({what} did not render, {without}: {why[:200]})")
    return None

# --------------------------------------------------------------------------
# PostScript highlighting
# --------------------------------------------------------------------------

def vocabulary():
    out = subprocess.run([str(PSANIM), "api", "--json"], capture_output=True, text=True, check=True).stdout
    return json.loads(out)

# Without the CLI (the browser job of CI imports this file for the playground
# page alone, scripts/playground_check.py) the vocabulary is empty; main() needs it.
API = vocabulary() if PSANIM.exists() else []
WORDS = {e["name"] for e in API}
TOKEN = re.compile(
    r"(?P<comment>%[^\n]*)"
    r"|(?P<string>\((?:\\.|[^()\\]|\((?:\\.|[^()\\])*\))*\))"
    r"|(?P<name>/[^\s()<>\[\]{}/%]*)"
    r"|(?P<number>[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?(?![^\s()<>\[\]{}/%]))"
    r"|(?P<brace>[{}\[\]]|<<|>>)"
    r"|(?P<word>[^\s()<>\[\]{}/%]+)"
)

def highlight_ps(code):
    out, pos = [], 0
    for m in TOKEN.finditer(code):
        out.append(html.escape(code[pos:m.start()]))
        kind, text = m.lastgroup, html.escape(m.group())
        if kind == "word":
            if m.group() in WORDS:
                out.append(f'<span class="t-anim" title="psanim">{text}</span>')
            else:
                out.append(text)
        else:
            out.append(f'<span class="t-{kind}">{text}</span>')
        pos = m.end()
    out.append(html.escape(code[pos:]))
    return "".join(out)

# --------------------------------------------------------------------------
# A small Markdown renderer: what these documents use, nothing more
# --------------------------------------------------------------------------

def slug(text):
    return re.sub(r"[^a-z0-9]+", "-", re.sub(r"<[^>]+>|`", "", text).lower()).strip("-")

def inline(text, link):
    codes = []
    def stash(m):
        codes.append(m.group(1))
        return f"\0{len(codes) - 1}\0"
    text = re.sub(r"`([^`]+)`", stash, text)
    text = html.escape(text, quote=False)
    # An image before a link: the link pattern would take its [alt](src).
    text = re.sub(r"!\[([^\]]*)\]\(([^)\s]+)\)",
                  lambda m: f'<img class="shot" src="{link(m.group(2))}" alt="{m.group(1)}" loading="lazy">', text)
    text = re.sub(r"\[([^\]]+)\]\(([^)\s]+)\)", lambda m: f'<a href="{link(m.group(2))}">{m.group(1)}</a>', text)
    text = re.sub(r"\*\*([^*]+)\*\*", r"<strong>\1</strong>", text)
    text = re.sub(r"(?<![\w*])\*([^*\n]+)\*(?![\w*])", r"<em>\1</em>", text)
    return re.sub(r"\0(\d+)\0", lambda m: f"<code>{html.escape(codes[int(m.group(1))])}</code>", text)

def markdown(text, link=lambda href: href):
    lines = text.split("\n")
    out, toc, i = [], [], 0
    def para(buf):
        if buf:
            out.append("<p>" + inline(" ".join(buf), link) + "</p>")
            buf.clear()
    buf = []
    while i < len(lines):
        line = lines[i]
        fence = re.match(r"^(\s*)```(.*)$", line)
        if fence:
            para(buf)
            lang = fence.group(2).strip().split()[0] if fence.group(2).strip() else ""
            body = []
            i += 1
            while i < len(lines) and not lines[i].strip().startswith("```"):
                body.append(lines[i][len(fence.group(1)):] if lines[i].startswith(fence.group(1)) else lines[i])
                i += 1
            code = "\n".join(body)
            inner = highlight_ps(code) if lang == "postscript" else html.escape(code)
            out.append(f'<pre class="code lang-{lang or "text"}"><code>{inner}</code></pre>')
        elif re.match(r"^#{1,4} ", line):
            para(buf)
            level = len(line) - len(line.lstrip("#"))
            title = line[level:].strip()
            anchor = slug(title)
            if level in (2, 3):
                toc.append((level, anchor, re.sub(r"`", "", title)))
            out.append(f'<h{level} id="{anchor}">{inline(title, link)}</h{level}>')
        elif line.startswith("|") and i + 1 < len(lines) and re.match(r"^\|[\s:|-]+\|\s*$", lines[i + 1]):
            para(buf)
            cells = lambda row: [c.strip() for c in re.split(r"(?<!\\)\|", row.strip().strip("|"))]
            head = cells(line)
            i += 2
            rows = []
            while i < len(lines) and lines[i].startswith("|"):
                rows.append(cells(lines[i]))
                i += 1
            i -= 1
            th = "".join(f"<th>{inline(c, link)}</th>" for c in head)
            trs = "".join("<tr>" + "".join(f"<td>{inline(c, link)}</td>" for c in r) + "</tr>" for r in rows)
            out.append(f'<div class="table"><table><thead><tr>{th}</tr></thead><tbody>{trs}</tbody></table></div>')
        elif re.match(r"^\s*([-*]|\d+\.) ", line):
            para(buf)
            ordered = bool(re.match(r"^\s*\d+\.", line))
            items = []
            while i < len(lines) and (re.match(r"^\s*([-*]|\d+\.) ", lines[i]) or (lines[i].startswith("  ") and lines[i].strip())):
                if re.match(r"^\s*([-*]|\d+\.) ", lines[i]):
                    items.append(re.sub(r"^\s*([-*]|\d+\.) ", "", lines[i]))
                else:
                    items[-1] += " " + lines[i].strip()
                i += 1
            i -= 1
            tag = "ol" if ordered else "ul"
            out.append(f"<{tag}>" + "".join(f"<li>{inline(x, link)}</li>" for x in items) + f"</{tag}>")
        elif line.startswith("> "):
            para(buf)
            out.append(f"<blockquote>{inline(line[2:], link)}</blockquote>")
        elif not line.strip():
            para(buf)
        else:
            buf.append(line.strip())
        i += 1
    para(buf)
    return "\n".join(out), toc

# --------------------------------------------------------------------------
# Pages
# --------------------------------------------------------------------------

# (output file, title, source Markdown relative to the repository, nav group)
DOCS = [
    ("guide/writing.html", "Writing an animation", "docs/authoring.md", "Guide"),
    ("guide/patterns.html", "Patterns", "skills/psanim/references/patterns.md", "Guide"),
    ("guide/craft.html", "Craft", "skills/psanim/references/craft.md", "Guide"),
    ("guide/pitfalls.html", "Pitfalls", "skills/psanim/references/pitfalls.md", "Guide"),
    ("guide/music.html", "A film to music", "skills/psanim/references/audio.md", "Guide"),
    ("guide/modes.html", "State, inputs, blur", "skills/psanim/references/modes.md", "Guide"),
    ("widgets/mac.html", "Widgets on your Mac", "docs/widgets-guide/mac.md", "Widgets"),
    ("widgets/config.html", "Configuring widgets", "docs/widgets-guide/config.md", "Widgets"),
    ("widgets/web.html", "Widgets in a web page", "docs/widgets-guide/web.md", "Widgets"),
    ("widgets/writing.html", "Writing your own", "docs/widgets-guide/writing.md", "Widgets"),
    ("libraries/stage.html", "Staging: boxes, themes, motions", "skills/psanim/references/stage.md", "Libraries"),
    ("libraries/type.html", "Type", "skills/psanim/references/type.md", "Libraries"),
    ("libraries/explain.html", "Diagrams, code, charts", "skills/psanim/references/explain.md", "Libraries"),
    ("libraries/ink.html", "Ink", "skills/psanim/references/ink.md", "Libraries"),
    ("libraries/storytelling.html", "Storytelling", "skills/psanim/references/storytelling.md", "Libraries"),
    ("libraries/physics.html", "Physics: balls, pins, pockets", "skills/psanim/references/physics.md", "Libraries"),
    ("libraries/pachinko.html", "Pachinko games", "skills/psanim/references/pachinko.md", "Libraries"),
    ("reference.html", "Vocabulary", None, "Reference"),
    ("guide/cli.html", "Command line", "docs/cli.md", "Reference"),
    ("guide/rust.html", "Rust API", "docs/rust.md", "Reference"),
    ("guide/browser.html", "Browser", "docs/wasm.md", "Reference"),
    ("guide/stability.html", "Stability", "docs/STABILITY.md", "Reference"),
    ("guide/widgets.html", "Widgets: design", "docs/widgets.md", "Design"),
    ("guide/architecture.html", "Architecture", "docs/architecture.md", "Design"),
    ("guide/vocabulary-design.html", "The expressive vocabulary", "docs/vocabulary-design.md", "Design"),
    ("guide/vocabulary-evaluation.html", "Evaluating the vocabulary", "docs/vocabulary-evaluation.md", "Design"),
    ("guide/pscat.html", "psanim and PSCat", "docs/pscat-integration.md", "Design"),
    ("guide/security.html", "Security", "docs/security.md", "Design"),
    ("guide/benchmarks.html", "Benchmarks", "docs/benchmarks.md", "Design"),
    ("guide/testing.html", "Testing", "docs/testing.md", "Design"),
    ("guide/roadmap.html", "Limits and roadmap", "docs/roadmap.md", "Design"),
]
BY_SOURCE = {src: out for out, _, src, _ in DOCS if src}
BY_SOURCE["skills/psanim/references/vocabulary.md"] = "reference.html"
BY_SOURCE["skills/psanim/references/vocabulary-libraries.md"] = "reference.html"
BY_SOURCE["docs/gallery.md"] = "gallery.html"
BY_SOURCE["web/widgets.html"] = "widgets.html"   # the live demo, copied to the site's root
BY_SOURCE["web/visualizers.html"] = "visualizers.html"   # the visualizers page, likewise

# The library chapters are a visual cookbook: every runnable example in
# them is rendered and shown, looping, under its code.
COOKBOOK = {"stage.md", "type.md", "explain.md", "ink.md", "storytelling.md", "physics.md", "pachinko.md"}
LIBRARIES = "pkstage pkmotion pktype pkdiagram pkcode pkchart pkink pkfigure pkpixel pkaudio pkphysics pkpachinko".split()

def with_films(text, stem):
    """Insert a marker after each runnable fence and render its film."""
    out, cur, films = [], None, []
    for n, line in enumerate(text.split("\n")):
        t = line.lstrip()
        out.append(line)
        if cur is None:
            if t.startswith("```postscript") and "partial" not in t:
                cur = (n + 2, [])
        elif t.startswith("```"):
            name = f"{stem}-{cur[0]}"
            films.append((name, "\n".join(cur[1]) + "\n"))
            out += ["", f"<!-- film: {name} -->", ""]
            cur = None
        else:
            cur[1].append(line)
    dest = SITE / "cookbook"
    dest.mkdir(exist_ok=True)
    engine = engine_id()
    for name, body in films:
        if not body.lstrip().startswith("%!PS"):
            use = " ".join(f"/{l} use" for l in LIBRARIES)
            body = ("<< /Size [640 360] /Duration 4 /FPS 30 /Background [0.05 0.06 0.09] >> animation\n"
                    f"{use}\n/scene {{\n{body}\n}} def\n")
        ps, mp4, stamp = dest / f"{name}.ps", dest / f"{name}.mp4", dest / f"{name}.engine"
        if (mp4.exists() and ps.exists() and ps.read_text() == body
                and stamp.exists() and stamp.read_text() == engine):
            continue                      # same example, same engine, since the last build
        stamp.unlink(missing_ok=True)
        ps.write_text(body)
        what = f"the cookbook film {name} (the example at line {name.rsplit('-', 1)[1]} of {stem}.md)"
        if draw(what, ["render", ps], mp4, NO_FILM) is None:
            ps.unlink()
        else:
            stamp.write_text(engine)
    return "\n".join(out)

_ENGINE = None

def engine_id():
    """What rendered the cookbook films, as build_gallery.sh keys its films:
    GALLERY_ENGINE_ID when set, else the binary's hash. A film made by
    another engine is rendered again. (CI does not cache site/cookbook, so
    this matters for local rebuilds.)"""
    global _ENGINE
    if _ENGINE is None:
        _ENGINE = os.environ.get("GALLERY_ENGINE_ID") or hashlib.sha256(PSANIM.read_bytes()).hexdigest()
    return _ENGINE

REPO_URL = "https://github.com/PSCatLabs/psanim"
# Where the site is published. A Markdown link to a page of it (how the docs
# link a page that has no Markdown source, such as pachinko.html, so the link
# works on GitHub too) becomes a link within the site.
SITE_URL = "https://pscatlabs.github.io/psanim/"

def source_link(page, site_path, repo_path=None, text="source"):
    """A link that opens a PostScript file in the source dialog. `site_path`
    is the file under site/; `repo_path` its place in the repository, if it
    has one, for the "On GitHub" link."""
    f = SITE / site_path
    data = f.read_text(errors="replace") if f.exists() else ""
    lines = len(data.rstrip("\n").split("\n")) if data else 0
    libs = " ".join(sorted({f"crates/psanim/lib/{m}.ps" for m in re.findall(r"/(pk[a-z]+)\s+use\b", data)}))
    github = f"{REPO_URL}/blob/main/{repo_path}" if repo_path else REPO_URL
    return (f'<a class="view-source" href="{rel(page, site_path)}" data-name="{html.escape(Path(site_path).name)}" '
            f'data-lines="{lines}" data-bytes="{len(data.encode())}" data-github="{github}" data-libs="{libs}">{text}</a>')

def source_dialog(page):
    return f"""<dialog id="source-dialog" class="source-dialog" aria-labelledby="source-name" data-blob="{REPO_URL}/blob/main/">
  <div class="source-head">
    <div class="source-title"><p class="source-name" id="source-name"></p><p class="source-meta" id="source-meta"></p></div>
    <div class="source-actions"><a id="source-github" href="{REPO_URL}">On GitHub</a><button type="button" id="source-close">Close</button></div>
    <p class="source-libs" id="source-libs" hidden></p>
  </div>
  <div class="source-body" id="source-body" tabindex="0" role="region" aria-label="Source code"></div>
</dialog>
<script src="{rel(page, 'source-viewer.js')}" defer></script>"""

NOT_RENDERED = '<p class="missing">The film was not rendered in this build.</p>'

def film_tag(page, name):
    if not (SITE / "cookbook" / f"{name}.mp4").exists():
        return NOT_RENDERED
    src = rel(page, f"cookbook/{name}.mp4")
    return (f'<figure class="film"><video src="{src}" autoplay loop muted playsinline '
            f'preload="metadata" style="width:100%;max-width:640px;height:auto;display:block;border-radius:6px"></video></figure>')

def embed_tag(page, name):
    src = rel(page, f"{name}.html")
    return (f'<figure class="embed"><iframe src="{src}" title="psanim {name}, live" loading="lazy" '
            f'style="width:100%;height:1540px;border:0;border-radius:6px;display:block;background:#0b0d12"></iframe></figure>')

def rel(from_page, to_page):
    depth = from_page.count("/")
    return "../" * depth + to_page

def linker(page, source):
    """Rewrite a Markdown link between sources into a link between pages."""
    base = (ROOT / source).parent
    def link(href):
        if href.startswith(SITE_URL):
            return rel(page, href[len(SITE_URL):] or "index.html")
        if re.match(r"^[a-z]+:", href) or href.startswith("#"):
            return href
        path, _, frag = href.partition("#")
        try:
            target = str((base / path).resolve().relative_to(ROOT))
        except ValueError:
            return href
        if target in BY_SOURCE:
            return rel(page, BY_SOURCE[target]) + (f"#{frag}" if frag else "")
        if target.startswith("docs/img/widgets/"):
            return rel(page, target[len("docs/"):])   # copied to the site's img/widgets/ (copy_assets)
        return f"https://github.com/PSCatLabs/psanim/blob/main/{target}"  # a file in the repository
    return link

DESCRIPTION = "psanim: programmable animation in PostScript, on the PSCat graphics engine."

def card_tags(page, card):
    """The tags from which Facebook, KakaoTalk and others make a shared link's preview:
    absolute addresses, and the picture's size, so that the first share shows it."""
    image, width, height, alt = card["image"]
    tags = [("property", "og:type", "website"), ("property", "og:site_name", "psanim"),
            ("property", "og:url", SITE_URL + page), ("property", "og:title", card["title"]),
            ("property", "og:description", card["description"]), ("property", "og:image", SITE_URL + image),
            ("property", "og:image:width", width), ("property", "og:image:height", height),
            ("property", "og:image:alt", alt), ("name", "twitter:card", "summary_large_image")]
    return f'<link rel="canonical" href="{SITE_URL}{page}">\n' + "".join(
        f'<meta {kind}="{key}" content="{html.escape(str(value))}">\n' for kind, key, value in tags)

def shell(page, title, body, toc=None, wide=False, card=None):
    """A whole page. `card`: what a link to it shows where it is shared: its title, its
    description (the page's own too) and (image, width, height, alt); without it, no preview."""
    nav = []
    top = [("index.html", "psanim"), ("gallery.html", "Gallery"), ("guide/writing.html", "Guide"),
           ("widgets/mac.html", "Widgets"), ("visualizers.html", "Visualizers"), ("pachinko.html", "Pachinko"),
           ("reference.html", "Reference"), ("playground.html", "Playground"), ("guide/architecture.html", "Design")]
    mark = f'<img src="{rel(page, "img/logo-mark.png")}" alt="" width="28" height="28">'
    top_html = "".join(
        f'<a class="{"brand" if i == 0 else ""}{" here" if out == page else ""}" href="{rel(page, out)}">{mark if i == 0 else ""}{name}</a>'
        for i, (out, name) in enumerate(top))
    side = ""
    if not wide:
        group = None
        for out, name, _, g in DOCS:
            if g != group:
                nav.append(f"<h4>{g}</h4>")
                group = g
            nav.append(f'<a class="{"here" if out == page else ""}" href="{rel(page, out)}">{name}</a>')
        on_page = ""
        if toc:
            on_page = "<h4>On this page</h4>" + "".join(
                f'<a class="toc l{lvl}" href="#{a}">{html.escape(t)}</a>' for lvl, a, t in toc if lvl == 2)
        side = f'<aside class="side"><nav>{"".join(nav)}</nav></aside>'
        body = f'<div class="doc">{side}<main class="prose">{body}</main><aside class="onpage">{on_page}</aside></div>'
    # The page exists when the site has the browser engine (build_licences).
    licences = f' · <a href="{rel(page, "licences.html")}">licences</a>' if (ROOT / "web/psanim.wasm").exists() else ""
    return f"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{html.escape(title)} · psanim</title>
<meta name="description" content="{html.escape(card["description"] if card else DESCRIPTION)}">
{card_tags(page, card) if card else ""}<link rel="stylesheet" href="{rel(page, 'site.css')}">
<link rel="icon" href="{rel(page, 'img/favicon.ico')}" sizes="32x32">
<link rel="icon" href="{rel(page, 'img/favicon-32.png')}" type="image/png">
<link rel="apple-touch-icon" href="{rel(page, 'img/favicon-180.png')}">
</head>
<body>
<header class="top"><nav>{top_html}</nav></header>
{body}
<footer class="foot">psanim · animation as PostScript programs · built on <a href="https://github.com/PSCatLabs/pscat">PSCat</a> · this site is generated by <code>scripts/build_site.py</code>{licences}</footer>
{source_dialog(page)}
</body>
</html>
"""

def write(page, content):
    path = SITE / page
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content)

def part(name):
    return (ROOT / "scripts/site" / name).read_text()

def build_docs():
    for out, title, source, _ in DOCS:
        if not source:
            continue
        path = ROOT / source
        if not path.exists():
            print(f"  (skipping {out}: no {source} yet)")
            continue
        text = path.read_text()
        if path.name in COOKBOOK:
            text = with_films(text, path.stem)
        # Diagrams: a line `<!-- diagram: name -->` in the Markdown is replaced.
        body, toc = markdown(text, linker(out, source))
        body = re.sub(r"<p>&lt;!-- film: ([a-z0-9-]+) --&gt;</p>", lambda m: film_tag(out, m.group(1)), body)
        body = re.sub(r"<p>&lt;!-- diagram: ([a-z-]+) --&gt;</p>", lambda m: part(m.group(1) + ".svg.html"), body)
        # A live page of the site in a frame: `<!-- embed: widgets -->` shows widgets.html.
        body = re.sub(r"<p>&lt;!-- embed: ([a-z-]+) --&gt;</p>", lambda m: embed_tag(out, m.group(1)), body)
        if source == "docs/architecture.md":
            # The ASCII overview becomes the drawn one.
            body = re.sub(r'<pre class="code lang-text"><code>\s*┌.*?</code></pre>', part("architecture.svg.html"), body, count=1, flags=re.S)
            body = body.replace('<h3 id="purity-by-rollback-using-postscript-s-own-checkpoint">',
                                part("lifecycle.svg.html") + '<h3 id="purity-by-rollback-using-postscript-s-own-checkpoint">', 1)
            body = body.replace('<h3 id="what-is-native-and-what-is-postscript">',
                                part("timescopes.svg.html") + '<h3 id="what-is-native-and-what-is-postscript">', 1)
            body = body.replace('<h2 id="errors-and-diagnostics">', part("export.svg.html") + '<h2 id="errors-and-diagnostics">', 1)
        write(out, shell(out, title, body, toc))

def build_reference():
    cats = json.loads(subprocess.run([str(PSANIM), "api", "--json"], capture_output=True, text=True, check=True).stdout)
    listing = subprocess.run([str(PSANIM), "api"], capture_output=True, text=True, check=True).stdout
    def md(*args):
        return subprocess.run([str(PSANIM), "api", *args, "--markdown"], capture_output=True, text=True, check=True).stdout
    # Category titles, in the table's order: the core's, then each library's.
    titles = re.findall(r"^## (.*)$", md() + "".join(md(lib) for lib in LIBRARIES), re.M)
    order = []
    for e in cats:
        if e["category"] not in order:
            order.append(e["category"])
    easings = re.search(r"^Easings: (.*)$", listing, re.M).group(1).split()
    transitions = re.search(r"^Transitions: (.*)$", listing, re.M).group(1).split()
    body = ['<h1>Vocabulary</h1>',
            f'<p class="lede">Every word psanim adds to PostScript, the core and the libraries: {len(cats)} of them. Generated from the table in '
            '<code>crates/psanim/src/api.rs</code>, the same one <code>psanim api</code> prints and the test suite checks '
            'against the interpreter. Stack effects read left to right, topmost operand last.</p>',
            '<input class="filter" type="search" placeholder="Filter words…" aria-label="Filter words" '
            'oninput="for (const e of document.querySelectorAll(\'.word\')) e.hidden = !e.textContent.toLowerCase().includes(this.value.toLowerCase())">']
    toc = []
    for cat, title in zip(order, titles):
        anchor = slug(title)
        toc.append((2, anchor, title.split(":")[0]))
        body.append(f'<h2 id="{anchor}">{html.escape(title)}</h2>')
        if cat in LIBRARIES:
            body.append(f'<p>Load with <code>/{cat} use</code>.</p>')
        if cat == "pkmotion":
            film = SITE / "motions.mp4"
            if draw("motions.mp4 (scripts/site/motions.ps)", ["render", ROOT / "scripts/site/motions.ps"], film,
                    "the vocabulary page has no film of the motions") is not None:
                body.append('<figure class="diagram"><video src="motions.mp4" autoplay loop muted playsinline '
                            'style="width:100%;height:auto;display:block;border-radius:6px"></video>'
                            '<figcaption>Every built-in motion on the same card: entrances arrive and leave by the '
                            'same motion, emphases fire once a cycle. Drawn by <code>scripts/site/motions.ps</code>.</figcaption></figure>')
        for e in [e for e in cats if e["category"] == cat]:
            stack = html.escape(e["stack"]).replace(f"  {e['name']}  ", f'  <b>{e["name"]}</b>  ')
            body.append(f'<div class="word" id="w-{e["name"]}"><pre class="stack">{stack}</pre>'
                        f'<p>{inline(e["summary"], lambda h: h)}</p></div>')
    body.append('<h2 id="easings">Easings</h2><p>For <code>ease</code>, <code>tween</code> and <code>keyframes</code>.</p>')
    # The chart is a psanim program: the engine draws its own curves.
    chart = SITE / "easings.png"
    if draw("easings.png (scripts/site/easings.ps)", ["frame", ROOT / "scripts/site/easings.ps", "--scale", "2"], chart,
            "the vocabulary page has no chart of the easings") is not None:
        body.append('<figure class="diagram"><img src="easings.png" alt="Eighteen easing curves plotted from 0 to 1" '
                    'style="width:100%;height:auto;display:block;border-radius:6px">'
                    '<figcaption>Input left to right, output bottom to top; the lines mark 0 and 1. '
                    'Drawn by <code>scripts/site/easings.ps</code>, a one-frame psanim program.</figcaption></figure>')
    body.append('<p class="chips">' + " ".join(f"<code>/{n}</code>" for n in easings) + "</p>")
    body.append('<h2 id="transitions">Transitions</h2><p>For <code>reel</code>.</p><p class="chips">'
                + " ".join(f"<code>/{n}</code>" for n in transitions) + "</p>")
    toc += [(2, "easings", "Easings"), (2, "transitions", "Transitions")]
    write("reference.html", shell("reference.html", "Vocabulary", "\n".join(body), toc))

# The order of the page: a curated sequence. A piece not named here goes after
# these, alphabetically, so a new piece shows up at the end until it is placed.
GALLERY_ORDER = [
    "orrery", "afterglow", "paper-boat", "tidewater", "murmuration", "taiji", "chalk-proof", "chalk-lecture", "directions", "evening-harbour",
    "tesseract", "lissajous", "halftone", "neon", "ripple", "letter", "epicycles", "one-frame",
    "birthday", "bars-you-can-hear", "canon", "circle-area", "complete-the-square", "end-credits", "fresh", "heron", "how-it-works",
    "buildfarm", "morph-clock", "campfire", "ship-it", "salt-roads", "twiddle", "typewriter-song", "new-years-eve", "departures",
    "news-sign", "kayaks", "huzzah", "builds-passed", "signage", "banner", "turing", "automata",
    "logo",
]

def signals_of(src):
    """The recordings a piece names with "% Signals: FILE.csv" lines (beside it)."""
    return re.findall(r"^% *Signals: *(\S+)", src.read_text(), re.M)

def audio_of(src):
    """The soundtrack a piece names with an "% Audio: FILE" line (beside it), or None."""
    found = re.findall(r"^% *Audio: *(\S+)", src.read_text(), re.M)
    return found[0] if found else None

# A soundtrack's credit (#195): "% Audio-Title:", "% Audio-Artist:", "% Audio-Licence:" and
# "% Audio-Source:" lines, passed to psanim as the flag each names.
CREDIT_KEYS = ["Title", "Artist", "Licence", "Source"]

def audio_credit_args(src):
    """The --audio-* credit flags a piece's "% Audio-KEY: value" lines give, as a list."""
    text, args = src.read_text(), []
    for k in CREDIT_KEYS:
        m = re.search(r"^% *Audio-" + k + r": *(.+?) *$", text, re.M)
        if m:
            args += [f"--audio-{k.lower()}", m.group(1)]
    return args

def credit_html(credit):
    """The credit shown beside a film: what the music is, whose, its licence, where it is from."""
    if not credit or not any(credit.values()):
        return ""
    what = ""
    if credit.get("title"):
        what = f"“{html.escape(credit['title'])}”"
    if credit.get("artist"):
        what += (" by " if what else "By ") + html.escape(credit["artist"])
    parts = [what] if what else []
    if credit.get("licence"):
        parts.append(html.escape(credit["licence"]))
    if credit.get("source"):
        src = credit["source"]
        parts.append(f'<a href="{html.escape(src)}">source</a>' if re.match(r"https?://", src)
                     else html.escape(src))
    return '<p class="credit">Music: ' + ", ".join(parts) + "</p>"

def read_roots_of(src):
    """The directories a piece that places other pieces may read, relative to it: "% ReadRoot: .." lines."""
    return re.findall(r"^% *ReadRoot: *(\S+)", src.read_text(), re.M)

def piece_info(src):
    """The piece's declaration, from the engine: every piece, rendered or not."""
    cmd = [str(PSANIM), "info", str(src), "--json"]
    for f in signals_of(src):
        cmd += ["--signals", str(src.parent / f)]
    for r in read_roots_of(src):
        cmd += ["--read-root", str((src.parent / r).resolve())]
    audio = audio_of(src)
    if audio:
        cmd += ["--audio", str(src.parent / audio)] + audio_credit_args(src)
    got = json.loads(subprocess.run(cmd, capture_output=True, text=True, check=True).stdout)
    movie = got["movie"]
    # The soundtrack's credit, as `info --audio` gives it: its lines over the file's own tags.
    movie["soundtrack_credit"] = (got.get("soundtrack") or {}).get("credit")
    return movie

def gallery_pieces():
    pieces = []
    timings_file = SITE / "gallery" / "timings.json"
    timings = json.loads(timings_file.read_text()).get("films", {}) if timings_file.exists() else {}
    for d in sorted((ROOT / "gallery").iterdir()):
        src = d / f"{d.name}.ps"
        if not src.exists():
            continue
        # What was rendered locally (scripts/build_gallery.sh) only adds the film, the timing and the still.
        out = SITE / "gallery" / d.name
        render = json.loads((out / "render.json").read_text()) if (out / "render.json").exists() else None
        readme = (d / "README.md").read_text() if (d / "README.md").exists() else ""
        pieces.append({"name": d.name, "src": src, "info": piece_info(src), "render": render, "readme": readme,
                       "has_video": (out / f"{d.name}.mp4").exists(), "poster": out / "poster.png",
                       "timing": timings.get(d.name)})
    pieces.sort(key=lambda p: (GALLERY_ORDER.index(p["name"]), "") if p["name"] in GALLERY_ORDER
                else (len(GALLERY_ORDER), p["name"]))
    return pieces

def piece_files(p):
    """The piece's other program files (a playlist, the scenes or components it
    places), copied beside its film so the source dialog can open them: the
    playlists first, then the PostScript files, by name."""
    d, n = p["src"].parent, p["name"]
    files = sorted(d.glob("*.playlist")) + sorted(f for f in d.glob("*.ps") if f.name != f"{n}.ps")
    out = SITE / "gallery" / n
    out.mkdir(parents=True, exist_ok=True)
    for f in files:
        shutil.copy(f, out / f.name)
    return [f.name for f in files]

def licence_files(p):
    """The licence texts kept with a piece (OFL*.txt, LICENSE*): copied beside its
    film, since the page offers the program for download on its own."""
    d, n = p["src"].parent, p["name"]
    files = sorted(f for g in ("OFL*.txt", "LICENSE*") for f in d.glob(g))
    out = SITE / "gallery" / n
    out.mkdir(parents=True, exist_ok=True)
    for f in files:
        shutil.copy(f, out / f.name)
    return [f.name for f in files]

def readme_linker(name, copied):
    """Links of a piece's README, as links of the gallery page: a file copied beside
    the film stays on the site, another film is its entry on the page, and the rest
    go where a guide's links would (linker)."""
    to_page = linker("gallery.html", f"gallery/{name}/README.md")
    def link(href):
        if href in copied:
            return f"gallery/{name}/{href}"
        film = re.fullmatch(r"\.\./([a-z0-9-]+)/(README\.md)?", href)
        if film and (ROOT / "gallery" / film.group(1) / f"{film.group(1)}.ps").exists():
            return f"#{film.group(1)}"
        return to_page(href)
    return link

def duration_text(seconds):
    """Seconds the way the table shows them: one decimal at most, none if whole ("37.6 s", "41 s")."""
    return f"{round(seconds, 1):g} s"

def refresh_still(p):
    """docs/img/gallery/NAME.jpg is kept in git. A poster rendered here, newer than it, replaces it
    (as scripts/build_gallery.sh would); with no render the committed still stays."""
    jpg = ROOT / "docs/img/gallery" / f"{p['name']}.jpg"
    poster = p["poster"]
    if poster.exists() and (not jpg.exists() or poster.stat().st_mtime > jpg.stat().st_mtime) and shutil.which("ffmpeg"):
        jpg.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", str(poster), "-vf", "scale=480:-2", "-q:v", "4", str(jpg)], check=True)
    return jpg.exists()

def render_cmd(p):
    """The command that renders a piece, with the recording it names in a
    "% Signals: FILE.csv" line and the directory a "% ReadRoot: DIR" line names, if any."""
    n = p["name"]
    sigs = signals_of(p["src"])
    roots = [os.path.normpath(f"gallery/{n}/{r}") for r in read_roots_of(p["src"])]
    audio = audio_of(p["src"])
    return (f"psanim render gallery/{n}/{n}.ps" + "".join(f" --signals gallery/{n}/{f}" for f in sigs)
            + "".join(f" --read-root {r}" for r in roots)
            + (f" --audio gallery/{n}/{audio}" if audio else "")
            + "".join(f" {shlex.quote(a)}" for a in (audio_credit_args(p["src"]) if audio else []))
            + f" -o {n}.mp4")

def build_gallery():
    pieces = gallery_pieces()
    cards, md_rows = [], []
    for p in pieces:
        n, info = p["name"], p["info"]
        title = (info or {}).get("title") or n
        desc = (info or {}).get("description") or ""
        # The README without its title line; its first heading is the page's.
        readme = re.sub(r"^# .*\n", "", p["readme"], count=1)
        licences = licence_files(p)
        readme_html, _ = markdown(readme, readme_linker(n, licences)) if readme else ("", [])
        # A film with a soundtrack, or sounds its ticks made (render.json's "sounds"), starts
        # unmuted: its controls play it with sound.
        muted = "" if audio_of(p["src"]) or (p["render"] or {}).get("sounds") else " muted"
        media = (f'<video controls loop{muted} playsinline preload="none" poster="gallery/{n}/poster.png" '
                 f'src="gallery/{n}/{n}.mp4"></video>') if p["has_video"] else '<div class="missing">not rendered yet: scripts/build_gallery.sh</div>'
        facts = ""
        if info:
            r = p["render"] or {}
            # From scripts/render_gallery.py: the film, poster and sheet together, as last rendered.
            # CPU seconds, not wall: the published build renders several films at once, so a
            # film's wall time depends on what ran beside it.
            t = p["timing"] if p["timing"] and p["timing"].get("cpu_seconds") is not None else None
            facts = (f'<dl class="facts"><div><dt>Canvas</dt><dd>{info["width"]}×{info["height"]}</dd></div>'
                     f'<div><dt>Length</dt><dd>{duration_text(info["duration"])} · {info["frames"]} frames</dd></div>'
                     f'<div><dt>Mode</dt><dd>{info["mode"]}</dd></div>'
                     + (f'<div><dt>Rendered</dt><dd>{t["cpu_seconds"]:.0f} s of CPU for the film, still and sheet, on {r["threads"]} thread{"s" if r["threads"] != 1 else ""}</dd></div>' if r and t
                        else f'<div><dt>Rendered</dt><dd>{r["total_seconds"]:.1f} s on {r["threads"]} thread{"s" if r["threads"] != 1 else ""}</dd></div>' if r else "")
                     + "</dl>")
        source = highlight_ps(p["src"].read_text())
        lines = p["src"].read_text().count("\n")
        files = piece_files(p)
        others = ("" if not files else '\n<p class="links">Its other files: ' + " · ".join(
            source_link("gallery.html", f"gallery/{n}/{f}", f"gallery/{n}/{f}", text=html.escape(f)) for f in files) + "</p>")
        if licences:
            others += ('\n<p class="links">Licence, to keep with a copy: ' + " · ".join(
                f'<a href="gallery/{n}/{f}">{html.escape(f)}</a>' for f in licences) + "</p>")
        cards.append(f"""<article class="piece" id="{n}">
<div class="media">{media}{credit_html((info or {}).get("soundtrack_credit"))}</div>
<div class="about">
<h2>{html.escape(title)}</h2>
<p class="lede">{html.escape(desc)}</p>
{facts}
<div class="readme">{readme_html}</div>
<pre class="code cmd"><code>{html.escape(render_cmd(p))}</code></pre>
<p class="links">{source_link("gallery.html", f"gallery/{n}/{n}.ps", f"gallery/{n}/{n}.ps")} · <a href="gallery/{n}/sheet.png">contact sheet</a> · <a href="gallery/{n}/poster.png">still</a> · <a href="gallery/{n}/{n}.mp4">mp4</a>{' · <a href="gallery/' + n + '/' + n + '.gif">gif</a>' if (SITE / "gallery" / n / f"{n}.gif").exists() else ''}</p>{others}
</div>
<details class="source"><summary>{n}.ps · {lines} lines of PostScript</summary><pre class="code lang-postscript"><code>{source}</code></pre></details>
</article>""")
        still = f"![{title}](img/gallery/{n}.jpg)" if refresh_still(p) else ""
        md_rows.append(f"| {still} | [{title}](../gallery/{n}/{n}.ps) | {desc} | {duration_text(info['duration'])}, {info['width']}x{info['height']}, {info['mode']} | `{render_cmd(p)}` |")
    head = ('<section class="page-head"><h1>Gallery</h1><p class="lede">' + str(len(pieces)) + ' films, each one PostScript file. '
            'Every frame you see is the program below it, run by the engine at that moment in time. '
            'Sources, stills and contact sheets are beside each film; the render command reproduces it.</p></section>')
    write("gallery.html", shell("gallery.html", "Gallery", head + "\n".join(cards), wide=True))
    # The same index as Markdown, for the repository.
    md = ["# Gallery", "",
          "Generated by `scripts/build_site.py` from each piece's declaration. The films themselves are",
          "rendered by `scripts/build_gallery.sh` into `site/gallery/` (not kept in git: they are",
          "reproducible from the sources).", "",
          "| | Piece | What it is | Shape | Render |", "|---|---|---|---|---|", *md_rows, "",
          "Each piece's directory has a README describing its techniques.", ""]
    (ROOT / "docs/gallery.md").write_text("\n".join(md))
    return pieces

def build_home(pieces):
    body = part("home.html")
    hello = (ROOT / "examples/hello.ps").read_text()
    body = body.replace("{{HELLO}}", highlight_ps(hello))
    first = (ROOT / "docs/authoring.md").read_text()
    snippet = re.search(r"```postscript\n(%!PS\n.*?)```", first, re.S).group(1)
    body = body.replace("{{FIRST}}", highlight_ps(snippet))
    strip = "".join(
        f'<a class="tile" href="gallery.html#{p["name"]}"><img loading="lazy" src="gallery/{p["name"]}/poster.png" alt="">'
        f'<span>{html.escape((p["info"] or {}).get("title") or p["name"])}</span></a>' for p in pieces)
    body = body.replace("{{STRIP}}", strip)
    for name in ["architecture", "lifecycle", "timescopes"]:
        body = body.replace("{{" + name.upper() + "}}", part(name + ".svg.html"))
    body = body.replace("{{WORDS}}", str(len(API)))
    body = body.replace("{{LIBRARIES}}", "".join(
        f'<a class="btn" href="{out}">{html.escape(name)}</a>' for out, name, _, g in DOCS if g == "Libraries"))
    write("index.html", shell("index.html", "Programmable animation in PostScript", body, wide=True))

# Playground examples from the library chapters (#41): (title, chapter, heading, which whole
# movie under it). The programs are the chapter's own, which the test suite runs as movies,
# so they play as written; one that moves or loses its heading stops the build.
LIBRARY_EXAMPLES = [
    ("Diagram: boxes, edges and notes arrive one by one (pkdiagram)", "skills/psanim/references/explain.md", "Putting them in a film", 0),
    ("Code typed in, one line singled out (pkcode)", "skills/psanim/references/explain.md", "Code", 0),
    ("Typing like a person: slips and backspaces (pktype)", "skills/psanim/references/type.md", "Typing like a person", 0),
    ("Beats joined by transitions: dissolve, push, rise, pop (pkmotion)", "skills/psanim/references/storytelling.md", "Join two beats with a transition", 0),
    ("Balls and pins (pkphysics)", "skills/psanim/references/physics.md", "Physics: balls, pins, walls and pockets (`pkphysics`)", 0),
]

def chapter_movie(path, heading, n):
    """The n-th whole movie (a `postscript` fence that starts with %!PS) under `heading` in a chapter."""
    text = (ROOT / path).read_text()
    m = re.search(r"^(#+) " + re.escape(heading) + r"\s*$", text, re.M)
    if not m:
        raise SystemExit(f"playground: no heading {heading!r} in {path}")
    rest = text[m.end():]
    nxt = re.search(r"^#{1," + str(len(m.group(1))) + r"} ", rest, re.M)
    section = rest[:nxt.start()] if nxt else rest
    movies = [b for b in re.findall(r"^```postscript\n(.*?)^```", section, re.S | re.M) if b.startswith("%!PS")]
    if n >= len(movies):
        raise SystemExit(f"playground: {path} under {heading!r} has {len(movies)} whole movies, wanted number {n}")
    return movies[n]

def build_playground():
    examples = {"Hello": (ROOT / "examples/hello.ps").read_text()}
    patterns = (ROOT / "skills/psanim/references/patterns.md").read_text()
    for title, block in re.findall(r"^## ([^\n]+)\n(?:(?!^## ).)*?```postscript\n(.*?)```", patterns, re.S | re.M):
        if not block.lstrip().startswith("%!PS"):
            block = ("%!PS\n<< /Size [640 360] /Duration 4 /FPS 30 /Background [0.05 0.06 0.09] >> animation\n\n/scene {\n"
                     + "\n".join("  " + l if l else l for l in block.rstrip("\n").split("\n")) + "\n} def\n")
        examples[title] = block
    for title, path, heading, n in LIBRARY_EXAMPLES:
        examples[title] = chapter_movie(path, heading, n)
    examples["Pointer (move over the canvas)"] = part("pointer.ps")
    examples["Printing (what it prints shows below)"] = part("printing.ps")
    body = part("playground.html").replace("{{EXAMPLES}}", json.dumps(examples))
    write("playground.html", shell("playground.html", "Playground", body, wide=True))

# The pachinko page: each game, live, and its scripted session as a film.
PACHINKO_ARGS = ["--duration", "30", "--scale", "2"]   # the session's 30 s, sharp on a high-density screen
# (name, program, session, poster time, film's aria-label)
PACHINKO_GAMES = [
    ("session", "widgets/pachinko.ps", "widgets/pachinko-session.csv", "15",       # the jackpot, paying out
     "A recorded pachinko session, ending in a jackpot"),
    ("abyss", "widgets/abyss.ps", "widgets/abyss-session.csv", "18",              # the second king, the Kraken
     "A recorded session of Abyss: the Lantern King beaten, then the Kraken"),
]

def pachinko_film(name, program, session, poster_at):
    """Render a game's session into site/pachinko/NAME.mp4 (and .png) when
    the widget, the session or the engine changed since the last build (a
    few seconds; CI keeps no copy of site/pachinko, so a published build
    renders it every time). The render's report (`--json`) is kept beside
    it, as the gallery keeps render.json. The report, or None if a render
    failed (`draw`): the page then says so."""
    dest = SITE / "pachinko"
    dest.mkdir(exist_ok=True)
    mp4, poster, stamp = dest / f"{name}.mp4", dest / f"{name}.png", dest / f".{name}.key"
    report = dest / f".{name}.render.json"
    # The version: a cache from before the report was kept renders again (#586).
    h = hashlib.sha256((engine_id() + " report 1").encode())
    for part_ in [(ROOT / program).read_bytes(), (ROOT / session).read_bytes(),
                  " ".join(PACHINKO_ARGS + [poster_at]).encode()]:
        h.update(hashlib.sha256(part_).digest())
    key = h.hexdigest()
    if mp4.exists() and poster.exists() and report.exists() and stamp.exists() and stamp.read_text() == key:
        return json.loads(report.read_text())
    stamp.unlink(missing_ok=True)
    common = [ROOT / program, "--signals", ROOT / session, *PACHINKO_ARGS]
    for what, args, out in [("film", ["render", *common, "--json"], mp4), ("poster", ["frame", *common, "--at", poster_at], poster)]:
        printed = draw(f"the {what} of the pachinko page's {name} ({program})", args, out, NO_FILM)
        if printed is None:
            return None
        if what == "film":
            report.write_text(printed)
    stamp.write_text(key)
    return json.loads(report.read_text())

def build_pachinko():
    # The programs the page plays, and the sessions, where the source links find them.
    (SITE / "widgets").mkdir(exist_ok=True)
    body = part("pachinko.html")
    for name, program, session, poster_at, label in PACHINKO_GAMES:
        for f in [program, session]:
            shutil.copy(ROOT / f, SITE / f)
        rendered = pachinko_film(name, program, session, poster_at)
        # The sounds the game made, mixed into the film (render's "sounds"), start it unmuted, as in the gallery.
        muted = "" if ((rendered or {}).get("sounds") or {}).get("mixed") else " muted"
        film = (f'<video controls loop{muted} playsinline preload="none" poster="pachinko/{name}.png" src="pachinko/{name}.mp4" '
                f'aria-label="{html.escape(label)}"></video>') if rendered is not None else \
            NOT_RENDERED
        cmd = f"psanim render {program} --signals {session} {' '.join(PACHINKO_ARGS)} -o {name}.mp4"
        tag = name.upper()
        body = (body.replace(f"{{{{SOURCE_{tag}}}}}", source_link("pachinko.html", program, program, text="view the source"))
                .replace(f"{{{{FILM_{tag}}}}}", film).replace(f"{{{{CMD_{tag}}}}}", html.escape(cmd)))
    write("pachinko.html", shell("pachinko.html", "Pachinko", body, wide=True))

# What a shared link to the New Year page shows. The picture is a frame of the film, kept in
# git: psanim frame gallery/new-years-eve/new-years-eve.ps --at 15.8 -o card.png, then
# ffmpeg -i card.png -vf "crop=1280:672:0:0,scale=1200:630" -q:v 3 docs/img/new-year-card.jpg
NEW_YEAR_CARD = {
    "title": "Happy New Year! 새해 복 많이 받으세요",
    "description": "A countdown, fireworks, Auld Lang Syne and a greeting in seven languages. Press play: it has sound.",
    "image": ("img/new-year-card.jpg", 1200, 630, "2027 in silver balloons, with fireworks and confetti over a city at night"),
}

# The same, for the page with only the countdown.
COUNTDOWN_CARD = NEW_YEAR_CARD | {
    "title": "새해 카운트다운 · New Year Countdown",
    "description": "새해까지 남은 시간 · The time left until midnight where you are, then fireworks.",
}

def countdown_page():
    """Only the live countdown, for a link sent to a phone (#891): no header, no text to read.
    Its address is shared: it stays countdown.html."""
    body = part("countdown.html")
    for tag, value in [("TITLE", html.escape(COUNTDOWN_CARD["title"])), ("DESCRIPTION", html.escape(COUNTDOWN_CARD["description"])),
                       ("CARD", card_tags("countdown.html", COUNTDOWN_CARD))]:
        body = body.replace("{{" + tag + "}}", value)
    return body

def build_new_year(pieces):
    """The New Year page (#888): the film, and the same program live, counting to the
    visitor's midnight. Its address is shared: it stays new-year.html."""
    n = "new-years-eve"
    p = next(p for p in pieces if p["name"] == n)
    out = SITE / "gallery" / n     # build_gallery put the licence there
    shutil.copy(p["src"], out / f"{n}.ps")
    shutil.copy(ROOT / "docs/img/new-year-card.jpg", SITE / "img/new-year-card.jpg")
    # The live part's picture until it runs, in any year: midnight without the year in balloons.
    (SITE / "new-year").mkdir(exist_ok=True)
    draw("the New Year page's still", ["frame", p["src"], "--param", "Year=0", "--at", "15.8"],
         SITE / "new-year/still.png", "the page has no picture before the countdown runs")
    film = (f'<video controls playsinline preload="none" poster="gallery/{n}/poster.png" src="gallery/{n}/{n}.mp4" '
            'aria-label="The film: midnight on New Year\'s Eve"></video>') if p["has_video"] else NOT_RENDERED
    markup = re.search(r"^```html\n(.*?)^```", p["readme"], re.S | re.M).group(1)
    body = part("new-year.html")
    for tag, value in [("FILM", film), ("LENGTH", f'{p["info"]["duration"]:g} seconds'),
                       ("SOURCE", source_link("new-year.html", f"gallery/{n}/{n}.ps", f"gallery/{n}/{n}.ps", text="read it")),
                       ("LICENCE", f"gallery/{n}/OFL.txt"), ("MARKUP", html.escape(markup))]:
        body = body.replace("{{" + tag + "}}", value)
    write("new-year.html", shell("new-year.html", "Happy New Year", body, wide=True, card=NEW_YEAR_CARD))
    write("countdown.html", countdown_page())

def build_eval():
    """The model comparison: the same briefs given to several models, each
    film with its source and, if a blind review was made, its scores. Built
    from out/eval4/ when that is there (it is not kept in the repository)."""
    src = ROOT / "out/eval4"
    if not src.exists():
        return
    dest = SITE / "eval"
    dest.mkdir(exist_ok=True)
    for f in list(src.glob("*-*.mp4")) + list(src.glob("*-*.ps")) + list(src.glob("*.md")):
        shutil.copy(f, dest / f.name)
    review, key = {}, {}
    if (src / "blind/review.json").exists() and (src / "blind-key.json").exists():
        review = json.loads((src / "blind/review.json").read_text())
        key = {f"{t.split('-')[0]}-{m}": t for t, m in json.loads((src / "blind-key.json").read_text()).items()}
    briefs = [("binsearch", "How binary search finds a number"), ("compound", "Interest on interest"), ("launch", "Measure it (kinetic type)")]
    body = ['<h1>Same brief, three models</h1>',
            '<p class="lede">Each film was written by a fresh agent from the psanim skill and a fixed brief, and is shown as the agent left it. '
            'Scores are from a blind review by another model (Codex), which saw the films as A, B and C: legibility, composition, motion, overall, out of 10. '
            '<a href="RULES.md">The rules the agents were given.</a></p>']
    for b, title in briefs:
        body.append(f'<h2 id="{b}">{html.escape(title)} <small style="font-weight:400;font-size:.6em"><a href="{b}.md">brief</a></small></h2>'
                    '<div style="display:grid;grid-template-columns:repeat(3,1fr);gap:18px;margin:0 0 36px">')
        for m in ["opus", "sonnet", "haiku"]:
            name = f"{b}-{m}"
            r = review.get(key.get(name, ""), {})
            score = (f'<p style="margin:6px 0;color:var(--dim);font-size:14px">legibility {r.get("legibility")} · composition {r.get("composition")} · '
                     f'motion {r.get("motion")} · <b style="color:var(--ink)">overall {r.get("overall")}</b></p>') if r else ""
            defects = "".join(f"<li>{html.escape(str(d))}</li>" for d in (r.get("defects") or [])[:3])
            video = (f'<video src="{name}.mp4" controls loop muted playsinline preload="metadata" style="width:100%;border-radius:6px;background:#000"></video>'
                     if (dest / f"{name}.mp4").exists() else "<p>not rendered</p>")
            body.append(f'<div><h3 style="margin:0 0 6px">{m} · {source_link("eval/index.html", f"eval/{name}.ps", text="view source")}</h3>{video}{score}'
                        f'<ul style="margin:0;padding-left:18px;color:var(--dim);font-size:13.5px">{defects}</ul></div>')
        body.append("</div>")
    write("eval/index.html", shell("eval/index.html", "Model comparison", "\n".join(body), wide=True))

# The logo's outputs, rendered from gallery/logo/logo.ps by scripts/build_logo.sh and kept in git.
LOGO_ASSETS = ["logo-mark.png", "logo-site.gif", "favicon.ico", "favicon-32.png", "favicon-180.png", "social-preview.png"]

# The licences of what is compiled into the browser engine, which scripts/build_wasm.sh
# puts beside web/psanim.wasm (the files a release ships: release.yml, "Archive").
ENGINE_NOTICES = {
    "THIRD_PARTY_NOTICES.md": "PSCat's list of what it has from others, and under which terms",
    "LICENSE-OFL": "SIL Open Font License",
    "fonts-LICENSE": "the fonts' own notices",
    "licenses-assets.json": "every asset and its licence, as data",
    "LICENSE-MIT": "PSCat, under MIT",
    "LICENSE-APACHE": "PSCat, under Apache-2.0",
}

def build_licences():
    """The notices beside the site's psanim.wasm, and the page the footer links. A missing
    one stops the build: the site does not serve the engine without them."""
    src, dest = ROOT / "web/third-party/pscat", SITE / "third-party/pscat"
    missing = [f for f in ENGINE_NOTICES if not (src / f).is_file() or not (src / f).stat().st_size]
    if missing:
        sys.exit(f"build_site.py: {src.relative_to(ROOT)} lacks {', '.join(missing)}: run scripts/build_wasm.sh")
    dest.mkdir(parents=True, exist_ok=True)
    for f in ENGINE_NOTICES:
        shutil.copy(src / f, dest / f)
    rows = "".join(f'<li><a href="third-party/pscat/{f}">{f}</a>: {html.escape(what)}</li>' for f, what in ENGINE_NOTICES.items())
    write("licences.html", shell("licences.html", "Licences", '<section class="page-head"><h1>Licences</h1>'
          '<p class="lede">The browser engine this site serves, <code>psanim.wasm</code>, has PSCat and its fonts compiled in. '
          f'These are their licences and notices.</p><ul>{rows}</ul></section>', wide=True))

def copy_assets():
    shutil.copy(ROOT / "scripts/site/site.css", SITE / "site.css")
    (SITE / "img").mkdir(exist_ok=True)
    for f in LOGO_ASSETS:
        shutil.copy(ROOT / "docs/img" / f, SITE / "img" / f)
    # Pictures the guide pages show (Markdown images under docs/img/widgets/).
    shutil.copytree(ROOT / "docs/img/widgets", SITE / "img/widgets", dirs_exist_ok=True)
    shutil.copy(ROOT / "scripts/site/source-viewer.js", SITE / "source-viewer.js")
    for f in ["psanim.js", "player.js", "drivers.js", "widget.js", "widget-core.js", "widget-worker.js",
              "audio-feed.js", "audio-analysis.js", "audio-worklet.js", "audio-context.js", "sound-out.js",
              "export.js", "export-worker.js", "mux.js"]:
        shutil.copy(ROOT / "web" / f, SITE / f)
    # The widgets demo and the visualizers page are pages of web/ as written;
    # on the site they get the favicon too, unless they already link an icon of their own.
    for page in ["widgets.html", "visualizers.html"]:
        demo = (ROOT / "web" / page).read_text()
        if not re.search(r'<link[^>]*\brel=["\']?(shortcut )?icon\b', demo, re.I):
            if "</head>" in demo:
                demo = demo.replace("</head>", '<link rel="icon" href="img/favicon.ico" sizes="32x32">\n'
                                    '<link rel="icon" href="img/favicon-32.png" type="image/png">\n</head>', 1)
            else:
                print(f"  (web/{page} has no </head>: copied without the favicon)")
        (SITE / page).write_text(demo)
    # The visualizers the page lists: the programs of widgets/visualizers/ and their list.
    viz = SITE / "visualizers"
    viz.mkdir(exist_ok=True)
    names = sorted(f.stem for f in (ROOT / "widgets/visualizers").glob("*.ps"))
    for n in names:
        shutil.copy(ROOT / f"widgets/visualizers/{n}.ps", viz / f"{n}.ps")
    (viz / "index.json").write_text(json.dumps(names))
    wasm = ROOT / "web/psanim.wasm"
    if wasm.exists():
        shutil.copy(wasm, SITE / "psanim.wasm")
        build_licences()
    else:
        print("  (no web/psanim.wasm: run scripts/build_wasm.sh for the live player)")

# Cloudflare Web Analytics (#367): page views and referrers for every page of
# the site. The token is public by design: it ships in the page.
ANALYTICS = ("<!-- Cloudflare Web Analytics --><script type='module' src='https://static.cloudflareinsights.com/beacon.min.js' "
             "data-cf-beacon='{\"token\": \"210a089c8c58406d8dd0d184a8e6133c\"}'></script><!-- End Cloudflare Web Analytics -->")

def add_analytics():
    """Put the analytics snippet once in every page, just before </body>,
    whether the page was generated or copied as written; then check that each
    has it exactly once, there. Run last: it covers every .html under site/."""
    bad = []
    for f in sorted(SITE.rglob("*.html")):
        text = f.read_text()
        if ANALYTICS not in text and "</body>" in text:
            i = text.rindex("</body>")
            text = text[:i] + ANALYTICS + "\n" + text[i:]
            f.write_text(text)
        end = text.rfind("</body>")
        if text.count(ANALYTICS) != 1 or end < 0 or not text[:end].rstrip().endswith(ANALYTICS):
            bad.append(str(f.relative_to(SITE)))
    if bad:
        sys.exit("the analytics snippet is not once, just before </body>, in: " + ", ".join(bad))

def main():
    if not PSANIM.exists():
        sys.exit("build the CLI first: cargo build --release")
    SITE.mkdir(exist_ok=True)
    copy_assets()
    build_docs()
    build_reference()
    pieces = build_gallery()
    build_home(pieces)
    build_playground()
    build_pachinko()
    build_new_year(pieces)
    build_eval()
    add_analytics()
    pages = len(list(SITE.rglob("*.html")))
    print(f"site: {pages} pages in {SITE.relative_to(ROOT)}/ (serve with: python3 -m http.server -d site 8000)")

if __name__ == "__main__":
    main()
