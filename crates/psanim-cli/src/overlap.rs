//! Two different texts that show through each other (#745): headings that
//! cross-fade in one place, a label left under another.
//!
//! The frames `check` draws say which strings lie over each other, by their
//! boxes ([`Suspects`]); a box says nothing of whether its text shows. So a
//! suspicious frame is drawn again, larger, by a second copy of the movie
//! that can leave a string out ([`PROLOGUE`]): what changes when a string
//! goes is its ink, whatever faded, covered, clipped or moved it. A pair is
//! noted only when both inks are strong, cross, and go on doing so.
//!
//! It would rather miss a case than be wrong: where it cannot tell (text
//! drawn as outlines, a movie with a `step` or a kept canvas), it is silent.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use psanim::{DrawnText, Meta, Movie, Options, Scale, raster};

use crate::text::shown;

/// Put before the movie's source: every word that shows a string shows it
/// unseen when it is one of the two the text signals name. A library's
/// procedures find these too: `bind` leaves a name alone where it is a
/// procedure. (`showcenter` is bound already, so it is defined again.) A
/// placed component looks its words up in `.base`, where libraries put
/// theirs.
const PROLOGUE: &str = "\
/.checkout? { dup /.check.a () textsignal eq { pop true } { /.check.b () textsignal eq } ifelse } bind def
/show { dup .checkout? { gsave 0 setalpha show currentpoint grestore moveto } { show } ifelse } bind def
/ashow { dup .checkout? { gsave 0 setalpha ashow currentpoint grestore moveto } { ashow } ifelse } bind def
/widthshow { dup .checkout? { gsave 0 setalpha widthshow currentpoint grestore moveto } { widthshow } ifelse } bind def
/awidthshow { dup .checkout? { gsave 0 setalpha awidthshow currentpoint grestore moveto } { awidthshow } ifelse } bind def
/xshow { 1 index .checkout? { gsave 0 setalpha xshow currentpoint grestore moveto } { xshow } ifelse } bind def
/showcenter { dup stringwidth pop 2 div neg 0 rmoveto show } def
[ /show /ashow /widthshow /awidthshow /xshow /showcenter ] { dup load .base 3 1 roll put } forall
";
const OUT: [&str; 2] = [".check.a", ".check.b"];

/// The width a suspicious frame is drawn at, in pixels.
const WIDTH: u32 = 480;
/// How long two texts must show through each other, in seconds, and how many
/// frames at least. Both read for about 0.43 of a straight cross-fade
/// ([`EVEN`]), so one of 0.5 s is noted and one of 0.3 s is not.
const LONG: f64 = 0.17;
const FRAMES: u64 = 3;
/// The least a text's ink differs from what is behind it (0 to 1, the
/// largest channel), and the weaker of the two as a share of the stronger:
/// under either it is faint, and the other reads over it.
const STRONG: f64 = 0.25;
const EVEN: f64 = 0.4;
/// The least of the rows its lower-case letters fill, and of the columns,
/// where a text's ink must be: with less in sight (a plate over the rest, a
/// wipe just begun) it does not read.
const ROWS: f64 = 0.6;
const COLUMNS: f64 = 0.4;
/// The least ink the two share, as a share of the smaller one's.
const CROSS: f64 = 0.05;
/// The most one text's size is of the other's: a label on a display word
/// many times its size reads.
const SIZES: f64 = 2.5;
/// The least change of a channel (of 255) that is ink.
const MARK: u8 = 8;
/// The most pairs drawn again, and the most frames looked at for one of
/// them among those that drew it, and past them.
const PAIRS: usize = 12;
const LOOKS: usize = 8;
/// How long the look may take by default, so that `check` stays quick.
pub const BUDGET: Duration = Duration::from_millis(500);
/// The most steps past a stretch of frames that drew a pair.
const PAST: u64 = 4;
/// The most strings of a frame that are compared.
const STRINGS: usize = 400;
/// The most pairs kept, and the most frames kept for all of them together:
/// a movie of `check --all` may draw other strings in every frame (#824).
const KEPT: usize = 1000;
const TIMES: usize = 500_000;
/// The most notes.
const LIST: usize = 5;

/// The pairs of strings whose boxes lie over each other, and in which of
/// the frames drawn: the first [`KEPT`] pairs and [`TIMES`] frames of them.
#[derive(Default)]
pub struct Suspects {
    pairs: BTreeMap<(String, String), BTreeSet<u64>>,
    times: usize,
}

/// The letters and digits of a string, in lower case: what it says.
fn says(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The part of a string's box its lower-case letters fill, about: the box
/// holds the face's whole ascent and descent, so lines set close touch.
fn band(b: [f64; 4]) -> [f64; 4] {
    let h = b[3] - b[1];
    [b[0], b[1] + 0.22 * h, b[2], b[1] + 0.72 * h]
}

fn meet(a: [f64; 4], b: [f64; 4]) -> Option<[f64; 4]> {
    let m = [
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ];
    (m[0] < m[2] && m[1] < m[3]).then_some(m)
}

/// Whether two boxes lie over each other as far as text goes: by a third of
/// the lower one's band, and by about a letter across. Sizes far apart do
/// not count.
fn over(a: &DrawnText, b: &DrawnText) -> bool {
    if a.size.max(b.size) > SIZES * a.size.min(b.size) {
        return false;
    }
    let (p, q) = (band(a.bbox), band(b.bbox));
    meet(p, q).is_some_and(|m| {
        let low = (p[3] - p[1]).min(q[3] - q[1]);
        m[3] - m[1] >= low / 3.0 && m[2] - m[0] >= 0.5 * a.size.min(b.size)
    })
}

/// Whether the strings may be two different texts: not one string drawn
/// twice (a shadow, an outline, a glow, one being typed), nor one changing
/// a few characters in place (a clock, a counter).
fn differ(a: &str, b: &str) -> bool {
    if a.contains(b) || b.contains(a) {
        return false;
    }
    let (n, m) = (a.chars().count(), b.chars().count());
    let same = a.chars().zip(b.chars()).filter(|(x, y)| x == y).count();
    2 * same < n.max(m)
}

impl Suspects {
    /// Take in the strings the frame `index` drew.
    pub fn add(&mut self, index: u64, text: &[DrawnText]) {
        if self.times >= TIMES {
            return;
        }
        let list: Vec<(&DrawnText, String)> = text
            .iter()
            .filter(|t| t.text.len() <= psanim::Signals::MAX_TEXT)
            .map(|t| (t, says(&t.text)))
            .filter(|(_, s)| s.chars().count() >= 3)
            .take(STRINGS)
            .collect();
        for (i, (a, sa)) in list.iter().enumerate() {
            for (b, sb) in &list[i + 1..] {
                if over(a, b) && differ(sa, sb) {
                    let key = if a.text <= b.text { (a, b) } else { (b, a) };
                    let key = (key.0.text.clone(), key.1.text.clone());
                    let room = self.pairs.len() < KEPT;
                    let frames = match self.pairs.entry(key) {
                        Entry::Occupied(e) => e.into_mut(),
                        Entry::Vacant(e) if room => e.insert(BTreeSet::new()),
                        Entry::Vacant(_) => continue,
                    };
                    self.times += usize::from(frames.insert(index));
                    if self.times >= TIMES {
                        return;
                    }
                }
            }
        }
    }
}

/// Two texts that show through each other from frame `from` to `to`.
struct Through {
    texts: [String; 2],
    from: u64,
    to: u64,
}

/// What a frame says of a pair.
#[derive(Clone, Copy, PartialEq)]
enum Seen {
    /// They do not lie over each other there.
    Apart,
    /// Their glyphs do not cross.
    Clear,
    /// The second is faint or covered; the first is (and the second may be).
    First,
    Second,
    Through,
}

/// The ink of one text where another lies over it: for each pixel how much
/// it changes when the text is left out, and how strong its marks are.
struct Ink {
    marks: Vec<u8>,
    strength: u8,
    /// The width of the place the marks are of.
    w: usize,
}

/// Where two strings lie over each other in a frame, in pixels, and the
/// rows of it that the lower-case letters of each fill.
struct Place {
    at: [usize; 4],
    rows: [(usize, usize); 2],
}

impl Ink {
    fn of(with: &[u8], without: &[u8], w: usize, [x0, y0, x1, y1]: [usize; 4]) -> Ink {
        let mut marks = Vec::with_capacity((x1 - x0) * (y1 - y0));
        for y in y0..y1 {
            let row = (y * w + x0) * 4..(y * w + x1) * 4;
            let (p, q) = (&with[row.clone()], &without[row]);
            let pixels = p.as_chunks::<4>().0.iter().zip(q.as_chunks::<4>().0);
            marks.extend(pixels.map(|(p, q)| {
                let change = |c: usize| p[c].abs_diff(q[c]);
                change(0).max(change(1)).max(change(2))
            }));
        }
        let mut inked: Vec<u8> = marks.iter().copied().filter(|v| *v > MARK).collect();
        inked.sort_unstable();
        // The edges of a glyph are half ink: the strong end is its colour.
        let strength = inked.get(inked.len() * 9 / 10).copied().unwrap_or(0);
        Ink {
            marks,
            strength,
            w: x1 - x0,
        }
    }

    fn strong(&self) -> f64 {
        f64::from(self.strength) / 255.0
    }

    /// Whether the text can be read by itself: its marks are strong, and
    /// enough of it is in sight, by the `rows` its letters fill.
    fn reads(&self, rows: (usize, usize)) -> bool {
        if self.strong() < STRONG {
            return false;
        }
        let on = |x: usize, y: usize| self.on(self.marks[y * self.w + x]);
        let (from, to) = rows;
        let lines = (from..to).filter(|y| (0..self.w).any(|x| on(x, *y)));
        let columns = (0..self.w).filter(|x| (from..to).any(|y| on(*x, y)));
        lines.count() as f64 >= ROWS * (to - from) as f64
            && columns.count() as f64 >= COLUMNS * self.w as f64
    }

    /// Whether the pixel value `v` is part of a glyph, not its soft edge.
    fn on(&self, v: u8) -> bool {
        v > MARK && v >= self.strength / 2
    }

    fn crosses(&self, other: &Ink) -> bool {
        let count = |i: &Ink| i.marks.iter().filter(|v| i.on(**v)).count();
        let both = self
            .marks
            .iter()
            .zip(&other.marks)
            .filter(|(p, q)| self.on(**p) && other.on(**q))
            .count();
        both as f64 >= CROSS * count(self).min(count(other)).max(1) as f64
    }
}

/// The second copy of the movie, which can leave two strings out.
struct Judge {
    movie: Movie,
    w: usize,
    h: usize,
    matte: [u8; 3],
    /// Whether the second of the pair was the faint one last.
    faint_second: bool,
}

impl Judge {
    fn draw(&mut self, out: [Option<&str>; 2], k: u64) -> Option<Vec<u8>> {
        for (name, text) in OUT.into_iter().zip(out) {
            self.movie.set_text(name, text);
        }
        let f = self.movie.render_frame(k).ok()?;
        let mut flat = Vec::new();
        raster::flatten_onto(f.premultiplied, self.matte, &mut flat);
        Some(flat)
    }

    /// Where the strings `a` and `b` lie over each other in the last frame
    /// drawn, in pixels: the largest place, where they are drawn often.
    fn place(&self, a: &str, b: &str) -> Option<Place> {
        let text = self.movie.frame_text();
        let area = |m: &[f64; 4]| (m[2] - m[0]) * (m[3] - m[1]);
        let of = |t: &str| text.iter().filter(|d| d.text == t).collect::<Vec<_>>();
        let (list_a, list_b) = (of(a), of(b));
        let (m, both) = list_a
            .iter()
            .flat_map(|x| list_b.iter().map(move |y| (x, y)))
            .filter(|(x, y)| over(x, y))
            .filter_map(|(x, y)| Some((meet(x.bbox, y.bbox)?, [x.bbox, y.bbox])))
            .max_by(|(p, _), (q, _)| area(p).total_cmp(&area(q)))?;
        let meta = self.movie.meta();
        let (s, ph) = (meta.scale, f64::from(meta.pixel_height));
        let px = |v: f64, n: usize| (v.max(0.0) as usize).min(n);
        let (x0, x1) = (
            px((m[0] * s).floor(), self.w),
            px((m[2] * s).ceil(), self.w),
        );
        let y0 = px((ph - m[3] * s).floor(), self.h);
        let y1 = px((ph - m[1] * s).ceil(), self.h);
        if x0 >= x1 || y0 >= y1 {
            return None;
        }
        let rows = both.map(|b| {
            let b = band(b);
            let row = |y: f64| px((ph - y * s).round(), self.h).clamp(y0, y1) - y0;
            (row(b[3]), row(b[1]))
        });
        // Under two rows there is no telling a letter from its edge.
        rows.iter()
            .all(|(from, to)| to - from >= 2)
            .then_some(Place {
                at: [x0, y0, x1, y1],
                rows,
            })
    }

    /// What frame `k` says of `a` and `b`; `None` when it cannot be drawn.
    /// The one that was faint in the frame before is drawn first: where it
    /// still is, the other need not be.
    fn see(&mut self, a: &str, b: &str, k: u64) -> Option<Seen> {
        let swap = self.faint_second;
        let (x, y) = if swap { (b, a) } else { (a, b) };
        let only_x = self.draw([None, Some(y)], k)?;
        let Some(place) = self.place(a, b) else {
            return Some(Seen::Apart);
        };
        let neither = self.draw([Some(x), Some(y)], k)?;
        let [rows_a, rows_b] = place.rows;
        let (rows_x, rows_y) = if swap {
            (rows_b, rows_a)
        } else {
            (rows_a, rows_b)
        };
        let ink_x = Ink::of(&only_x, &neither, self.w, place.at);
        let (x_faint, y_faint) = if swap {
            (Seen::First, Seen::Second)
        } else {
            (Seen::Second, Seen::First)
        };
        if !ink_x.reads(rows_x) {
            return Some(x_faint);
        }
        let only_y = self.draw([Some(x), None], k)?;
        let ink_y = Ink::of(&only_y, &neither, self.w, place.at);
        let (p, q) = (ink_x.strong(), ink_y.strong());
        Some(if !ink_y.reads(rows_y) || q < EVEN * p {
            self.faint_second = !swap;
            y_faint
        } else if p < EVEN * q {
            x_faint
        } else if ink_x.crosses(&ink_y) {
            Seen::Through
        } else {
            Seen::Clear
        })
    }
}

/// What the look at the suspicious pairs came to.
#[derive(Default)]
pub struct Report {
    found: Vec<Through>,
    /// The pairs whose boxes lay over each other, and how many were drawn
    /// again before the time was up.
    pub pairs: usize,
    pub looked_at: usize,
}

/// Draw the suspicious frames of a pure movie again and find the pairs that
/// show through each other for long, in frames `first` to `last`, until
/// `deadline`.
pub fn look(
    source: &str,
    opts: &Options,
    suspects: &Suspects,
    (first, last): (u64, u64),
    matte: [u8; 3],
    deadline: Option<Instant>,
) -> Report {
    let mut report = Report {
        pairs: suspects.pairs.len(),
        ..Report::default()
    };
    let late = || deadline.is_some_and(|d| Instant::now() >= d);
    if report.pairs == 0 || late() {
        return report;
    }
    let mut opts = opts.clone();
    opts.scale = Scale::Width(WIDTH);
    // The movie itself loaded; if this copy does not, there is no telling.
    let Ok(mut movie) = Movie::load(&format!("{PROLOGUE}{source}"), &opts) else {
        return report;
    };
    movie.set_text_check(true);
    // A kept layer would hold a string that is now left out.
    movie.set_layer_cache_bytes(0);
    let meta = movie.meta();
    let (w, h) = (meta.pixel_width as usize, meta.pixel_height as usize);
    let need = ((LONG * meta.fps).ceil() as u64).max(FRAMES);
    let mut judge = Judge {
        movie,
        w,
        h,
        matte,
        faint_second: false,
    };
    let mut pairs: Vec<_> = suspects.pairs.iter().collect();
    // A cross-fade is in a few frames: those pairs first, before the time is
    // spent on texts that lie over each other all along.
    pairs.sort_by_key(|(_, frames)| frames.len());
    for ((a, b), frames) in pairs.into_iter().take(PAIRS) {
        if late() {
            break;
        }
        report.looked_at += 1;
        let mut seen: BTreeMap<u64, Option<Seen>> = BTreeMap::new();
        let see = |k: u64| {
            *seen
                .entry(k)
                .or_insert_with(|| if late() { None } else { judge.see(a, b, k) })
        };
        if let Some((from, to)) = span(frames, (first, last), need, see) {
            report.found.push(Through {
                texts: [a.clone(), b.clone()],
                from,
                to,
            });
        }
    }
    report.found.sort_by_key(|t| t.from);
    report
}

/// A run of at least `need` frames that show a pair through each other, by
/// what `see` says of a frame. It looks at frames spread over those that
/// drew the pair; then between two of them where the first text reads at one
/// and the second at the other (one has faded into the other); then past
/// each stretch of them, for as long as the two lie over each other: a
/// sample may meet a cross-fade at its very start.
fn span(
    frames: &BTreeSet<u64>,
    (first, last): (u64, u64),
    need: u64,
    mut see: impl FnMut(u64) -> Option<Seen>,
) -> Option<(u64, u64)> {
    let step = (need / 2).max(1);
    let long = |k: u64, see: &mut dyn FnMut(u64) -> Option<Seen>| {
        // That many frames on end, each looked at: what comes and goes is
        // not long. Then how far it reaches, by steps.
        let (mut from, mut to) = (k, k);
        while to - from + 1 < need && to < last && see(to + 1) == Some(Seen::Through) {
            to += 1;
        }
        while to - from + 1 < need && from > first && see(from - 1) == Some(Seen::Through) {
            from -= 1;
        }
        (to - from + 1 >= need).then(|| (edge(from, first, step, see), edge(to, last, step, see)))
    };
    let list: Vec<u64> = frames.iter().copied().collect();
    // Looks closer than `need` tell nothing more: no stretch that counts
    // fits between them. The ends of each run are kept, to go on from.
    let mut apart: Vec<u64> = Vec::new();
    for run in list.chunk_by(|a, b| b - a <= need) {
        apart.push(run[0]);
        for k in &run[1..] {
            if k - apart[apart.len() - 1] >= need || *k == run[run.len() - 1] {
                apart.push(*k);
            }
        }
    }
    let picks = psanim::sheet::spread(apart.len() as u64, LOOKS.min(apart.len()));
    let mut said: Vec<(u64, Seen)> = Vec::new();
    for k in picks.into_iter().map(|i| apart[i as usize]) {
        let s = see(k)?;
        if s == Seen::Through
            && let Some(found) = long(k, &mut see)
        {
            return Some(found);
        }
        said.push((k, s));
    }
    for pair in said.windows(2) {
        let ((mut lo, from), (mut hi, to)) = (pair[0], pair[1]);
        if !matches!(
            (from, to),
            (Seen::First, Seen::Second) | (Seen::Second, Seen::First)
        ) {
            continue;
        }
        while hi - lo > 1 {
            let mid = lo.midpoint(hi);
            match see(mid)? {
                Seen::Through => match long(mid, &mut see) {
                    Some(found) => return Some(found),
                    None => break,
                },
                s if s == from => lo = mid,
                s if s == to => hi = mid,
                _ => break,
            }
        }
    }
    let mut looks = 0;
    for run in list.chunk_by(|a, b| b - a <= need) {
        for up in [true, false] {
            let mut k = if up { run[run.len() - 1] } else { run[0] };
            for _ in 0..PAST {
                k = if up { k + need } else { k.saturating_sub(need) };
                if k < first || k > last || frames.contains(&k) || looks == LOOKS {
                    break;
                }
                looks += 1;
                match see(k)? {
                    Seen::Through => {
                        if let Some(found) = long(k, &mut see) {
                            return Some(found);
                        }
                    }
                    Seen::Apart => break,
                    _ => {}
                }
            }
        }
    }
    None
}

/// How far from frame `k` toward `end` a pair goes on showing through:
/// by longer and longer steps (a gap between two of them is not seen), then
/// to the frame.
fn edge(k: u64, end: u64, mut step: u64, see: &mut dyn FnMut(u64) -> Option<Seen>) -> u64 {
    let mut through = |k: u64| see(k) == Some(Seen::Through);
    let mut good = k;
    loop {
        let next = if end >= k {
            (good + step).min(end)
        } else {
            good.saturating_sub(step).max(end)
        };
        if next == good {
            return good;
        }
        if through(next) {
            good = next;
            step *= 2;
            continue;
        }
        let mut bad = next;
        while good.abs_diff(bad) > 1 {
            let mid = good.midpoint(bad);
            if through(mid) {
                good = mid;
            } else {
                bad = mid;
            }
        }
        return good;
    }
}

impl Report {
    /// The notes: one for each time, naming the pair with the most to say (a
    /// join of two pages of text puts many over each other at once).
    pub fn notes(&self, meta: &Meta) -> Vec<String> {
        let mut times: Vec<Vec<&Through>> = Vec::new();
        for t in &self.found {
            match times.last_mut() {
                Some(g) if g.iter().any(|o| t.from <= o.to) => g.push(t),
                _ => times.push(vec![t]),
            }
        }
        let long = |t: &&&Through| says(&t.texts[0]).len().min(says(&t.texts[1]).len());
        let mut notes: Vec<String> = times
            .iter()
            .take(LIST)
            .filter_map(|g| Some((g, *g.iter().max_by_key(long)?)))
            .map(|(g, t)| {
                let more = match g.len() - 1 {
                    0 => String::new(),
                    n => format!(" (and {n} more pair{} then)", if n == 1 { "" } else { "s" }),
                };
                // Four frames of it, the ends among them.
                let at = |i: u64| t.from + (t.to - t.from) * i / 3;
                let mut show: Vec<u64> = (0..4).map(at).collect();
                show.dedup();
                let show: Vec<String> = show.iter().map(u64::to_string).collect();
                format!(
                    "two texts show through each other: ({}) and ({}){more}, frames {} to {} (t={:.2}s to {:.2}s), both strong enough to read. If that is not meant, let one go before the other comes, or move one (`psanim sheet --frame {}` to see it)",
                    shown(&t.texts[0]),
                    shown(&t.texts[1]),
                    t.from,
                    t.to,
                    meta.time_of(t.from),
                    meta.time_of(t.to),
                    show.join(","),
                )
            })
            .collect();
        if times.len() > LIST {
            let n = times.len() - LIST;
            notes.push(format!(
                "texts show through each other at {n} more time{}",
                if n == 1 { "" } else { "s" }
            ));
        }
        notes
    }
}
