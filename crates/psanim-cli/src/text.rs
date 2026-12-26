//! What `psanim check` makes of the text the sampled frames drew: a
//! character with no glyph, text partly off the canvas, type too small to
//! read at the size the movie renders.
//!
//! The text comes from PSCat's record of what `show` painted
//! ([`psanim::Movie::frame_text`]): each string's box is its glyphs'
//! advances by the face's ascent and descent, in the coordinates it was
//! drawn in. Only text that holds still is judged for its place and size,
//! the same string, font and box in the frame after: text sliding in from
//! an edge, or growing as it enters, is on its way somewhere.

use std::collections::BTreeMap;

use psanim::{DrawnText, Meta};

/// The text one sampled frame drew, and the next frame's, if it was drawn.
pub struct Drawn {
    pub index: u64,
    pub time: f64,
    pub text: Vec<DrawnText>,
    /// For each string, whether its box on the canvas shows marks
    /// ([`shows`]).
    pub shows: Vec<bool>,
    /// For each string, whether marks reach each edge of the canvas
    /// (left, right, bottom, top) along its box ([`reaches`]).
    pub reaches: Vec<[bool; 4]>,
    pub next: Option<Vec<DrawnText>>,
}

/// Whether the part of `t`'s box on the canvas holds more than one colour
/// in the frame `flat` (RGBA, `w` by `h` pixels): text clipped away, faded
/// out or covered leaves its box one flat colour, and is not judged for
/// its place or size.
pub fn shows(flat: &[u8], w: usize, h: usize, meta: &Meta, t: &DrawnText) -> bool {
    let s = meta.scale;
    let ph = f64::from(meta.pixel_height);
    let px = |v: f64, n: usize| (v.max(0.0) as usize).min(n);
    let (x0, x1) = (
        px((t.bbox[0] * s).floor(), w),
        px((t.bbox[2] * s).ceil(), w),
    );
    let (y0, y1) = (
        px((ph - t.bbox[3] * s).floor(), h),
        px((ph - t.bbox[1] * s).ceil(), h),
    );
    let mut first: Option<[u8; 3]> = None;
    for y in y0..y1 {
        for x in x0..x1 {
            let i = (y * w + x) * 4;
            let Some(p) = flat.get(i..i + 3) else {
                return false;
            };
            let c = [p[0] >> 4, p[1] >> 4, p[2] >> 4];
            match first {
                None => first = Some(c),
                Some(f) if f != c => return true,
                _ => {}
            }
        }
    }
    false
}

/// The fewest lines of pixels in from an edge [`reaches`] looks at.
const EDGE_LINES: usize = 3;

/// Whether marks reach each edge of the canvas (left, right, bottom, top)
/// where `t`'s box crosses it, in the frame `flat` (RGBA, `w` by `h`
/// pixels): one of the outermost lines of pixels along that edge, over the
/// box's extent, holds more than one colour. It looks a quarter of the em
/// in (the slack a box has past an edge), and at least three lines, so a
/// gap between letters at the edge is crossed; a run of spaces wider than
/// that is not, and text cut there, past the gap, is missed. A string cut off at an edge
/// has glyphs running across it. A string whose box only reaches past it
/// because a clip, a window or a mask inside the canvas cuts it first (a
/// rolling digit's neighbours, PSCat's recorded box not knowing the clip)
/// leaves that edge one flat colour. Each line is judged on its own, so
/// a rule or a border along the edge is not taken for ink.
pub fn reaches(flat: &[u8], w: usize, h: usize, meta: &Meta, t: &DrawnText) -> [bool; 4] {
    let s = meta.scale;
    let ph = f64::from(meta.pixel_height);
    let px = |v: f64, n: usize| (v.max(0.0) as usize).min(n);
    let (x0, x1) = (
        px((t.bbox[0] * s).floor(), w),
        px((t.bbox[2] * s).ceil(), w),
    );
    let (y0, y1) = (
        px((ph - t.bbox[3] * s).floor(), h),
        px((ph - t.bbox[1] * s).ceil(), h),
    );
    let colour = |x: usize, y: usize| {
        let i = (y * w + x) * 4;
        flat.get(i..i + 3)
            .map(|p| [p[0] >> 4, p[1] >> 4, p[2] >> 4])
    };
    let varies = |cells: &mut dyn Iterator<Item = (usize, usize)>| {
        let mut first = None;
        for (x, y) in cells {
            let c = colour(x, y);
            match first {
                None => first = Some(c),
                Some(f) if f != c => return true,
                _ => {}
            }
        }
        false
    };
    let n = ((EDGE_SLACK * t.size * s).ceil() as usize).max(EDGE_LINES);
    let row = |y: usize| varies(&mut (x0..x1).map(|x| (x, y)));
    let col = |x: usize| varies(&mut (y0..y1).map(|y| (x, y)));
    [
        (0..n.min(w)).any(col),
        (w.saturating_sub(n)..w).any(col),
        // Pixel rows run down: the canvas's bottom is the last row.
        (h.saturating_sub(n)..h).any(row),
        (0..n.min(h)).any(row),
    ]
}

/// The smallest em `check` takes as legible, as a fraction of the canvas's
/// shorter side: 1.2 vmin, 8.6 units at 1280x720 (a capital about 6
/// pixels tall), 13 at 1920x1080. The skill asks for 3 vmin for a label;
/// this floor is well under it, for type nobody can read. It is a fraction,
/// not pixels: a widget's small canvas is drawn at its host's scale (twice
/// on a Retina screen), so a canvas unit is not an output pixel.
pub const MIN_EM_VMIN: f64 = 0.012;
/// How far past an edge a box may reach before its text is taken as cut
/// off, as a fraction of the em: the box holds the face's whole ascent and
/// descent, and a glyph's ink rarely fills it.
const EDGE_SLACK: f64 = 0.25;
/// The most strings a warning lists.
const LIST: usize = 5;

/// The string as a warning shows it: `?` for a character with no glyph,
/// long ones cut.
pub fn shown(text: &str) -> String {
    let t: String = text.trim().replace('\u{FFFD}', "?");
    if t.chars().count() > 40 {
        format!("{}...", t.chars().take(37).collect::<String>())
    } else {
        t
    }
}

/// The text is drawn again in the next frame, in the same place and size
/// (to half a canvas unit: a slow drift is still on its way).
fn held(t: &DrawnText, next: &[DrawnText]) -> bool {
    next.iter().any(|n| {
        n.text == t.text
            && n.font == t.font
            && (n.size - t.size).abs() <= 0.005 * t.size
            && n.bbox.iter().zip(t.bbox).all(|(a, b)| (a - b).abs() <= 0.5)
    })
}

/// How far `t`'s box runs past each edge of a `w` by `h` canvas (left,
/// right, bottom, top), in canvas units: negative inside it.
fn past(t: &DrawnText, w: f64, h: f64) -> [f64; 4] {
    let [x0, y0, x1, y1] = t.bbox;
    [-x0, x1 - w, -y0, y1 - h]
}

/// The smallest legible em at `time`, in canvas units, and whether the
/// movie declared it: a `/TypeFloor` span holding `time` (the smallest of
/// them, if several do), else the movie's film-wide `/TypeFloor`, else
/// [`MIN_EM_VMIN`] of the canvas.
pub fn min_em(meta: &Meta, time: f64) -> (f64, bool) {
    let spanned = meta
        .type_floor_spans
        .iter()
        .filter(|[a, b, _]| *a <= time && time <= *b)
        .map(|s| s[2])
        .reduce(f64::min);
    match spanned.or(meta.type_floor) {
        Some(f) => (f, true),
        None => (MIN_EM_VMIN * f64::from(meta.width.min(meta.height)), false),
    }
}

/// Warnings about the sampled frames' text. `byte_fonts` are the fonts
/// already named for UTF-8 shown in a font that reads bytes, which this
/// does not report again.
pub fn judge(meta: &Meta, drawn: &[Drawn], byte_fonts: &[String]) -> Vec<String> {
    let (w, h) = (f64::from(meta.width), f64::from(meta.height));
    let mut warnings = Vec::new();
    // Per font: the first string with a character it has no glyph for.
    let mut no_glyph: BTreeMap<&str, (&Drawn, &DrawnText)> = BTreeMap::new();
    // Per string: the first frame it was cut off at an edge.
    let mut cut: BTreeMap<&str, (&Drawn, &DrawnText, [bool; 4])> = BTreeMap::new();
    // Per string: the first frame it was too small, and the floor then.
    let mut small: BTreeMap<&str, (&Drawn, &DrawnText, (f64, bool))> = BTreeMap::new();
    for d in drawn {
        for (i, t) in d.text.iter().enumerate() {
            // UTF-8 in a byte font is reported by the warning that says so:
            // its lead bytes draw as accents, other non-ASCII characters
            // beside the blank. A blank with none is a byte of its own.
            let misread_utf8 = byte_fonts.contains(&t.font)
                && t.text.chars().any(|c| !c.is_ascii() && c != '\u{FFFD}');
            if t.text.contains('\u{FFFD}') && !misread_utf8 {
                no_glyph.entry(&t.font).or_insert((d, t));
            }
            let shown_here = d.shows.get(i).copied().unwrap_or(false);
            if t.text.trim().is_empty()
                || !shown_here
                || !d.next.as_ref().is_some_and(|n| held(t, n))
            {
                continue;
            }
            let [x0, y0, x1, y1] = t.bbox;
            let area = (x1 - x0) * (y1 - y0);
            let inside = (x1.min(w) - x0.max(0.0)).max(0.0) * (y1.min(h) - y0.max(0.0)).max(0.0);
            // Mostly on the canvas: a string parked off it is not a cut-off
            // one.
            if area <= 0.0 || inside * 2.0 < area {
                continue;
            }
            // Past an edge, with its marks reaching that edge.
            let reach = d.reaches.get(i).copied().unwrap_or([true; 4]);
            let over = past(t, w, h)
                .iter()
                .zip(reach)
                .filter(|(_, r)| *r)
                .map(|(o, _)| *o)
                .fold(f64::MIN, f64::max);
            // A string larger than the canvas bleeds off it on purpose.
            let fits = x1 - x0 <= w && y1 - y0 <= h;
            let bleeds = meta.bleed.iter().any(|[a, b]| *a <= d.time && d.time <= *b);
            if fits && !bleeds && over > EDGE_SLACK * t.size {
                cut.entry(&t.text).or_insert((d, t, reach));
            }
            let floor = min_em(meta, d.time);
            if t.size < floor.0 && t.text.chars().any(char::is_alphanumeric) {
                small.entry(&t.text).or_insert((d, t, floor));
            }
        }
    }
    for (font, (d, t)) in no_glyph.iter().take(LIST) {
        warnings.push(format!(
            "frame {} (t={:.2}s): ({}) in /{font} has a character the font has no glyph for (shown as ?), so it draws nothing there. A byte above 127 means what the font's encoding says, not Latin-1: type the character as UTF-8 in a face that reads it (`face`, or `unicodefont` on a findfont font; a pixel face keeps its own characters), or keep to characters the font has",
            d.index,
            d.time,
            shown(&t.text),
        ));
    }
    let mut cuts: Vec<_> = cut.values().collect();
    cuts.sort_by_key(|(d, _, _)| d.index);
    for (d, t, reach) in cuts.iter().take(LIST) {
        let [x0, y0, x1, y1] = t.bbox;
        let mut edges = Vec::new();
        for ((over, edge), r) in past(t, w, h)
            .into_iter()
            .zip(["left", "right", "bottom", "top"])
            .zip(reach)
        {
            if *r && over > EDGE_SLACK * t.size {
                edges.push(format!("the {edge} edge by {over:.0}"));
            }
        }
        warnings.push(format!(
            "frame {} (t={:.2}s): the text ({}) runs past {} (canvas units; its box x {x0:.0}..{x1:.0}, y {y0:.0}..{y1:.0} on a {w:.0}x{h:.0} canvas), and holds there: part of it is cut off. Move it in, set it smaller or fit it to a box; text the framing crops on purpose (a camera move, a strip running off the edge) is declared with `/Bleed [{:.1} {:.1}]` in `animation`, spans of seconds",
            d.index,
            d.time,
            shown(&t.text),
            edges.join(" and "),
            d.time.floor(),
            d.time.ceil(),
        ));
    }
    if cuts.len() > LIST {
        warnings.push(format!(
            "and {} more strings cut off at an edge",
            cuts.len() - LIST
        ));
    }
    if !small.is_empty() {
        let mut list: Vec<_> = small.values().collect();
        list.sort_by_key(|(d, _, _)| d.index);
        let listed = &list[..list.len().min(LIST)];
        // One floor for every string listed is said once; floors that
        // differ (`/TypeFloor` spans) are said after each string.
        let one = listed.iter().all(|(_, _, f)| *f == listed[0].2);
        let named: Vec<String> = listed
            .iter()
            .map(|(d, t, (floor, _))| {
                format!(
                    "({}) at {:.1} from t={:.2}s{}",
                    shown(&t.text),
                    t.size,
                    d.time,
                    if one {
                        String::new()
                    } else {
                        format!(" (under {floor:.1})")
                    }
                )
            })
            .collect();
        let default = format!("{:.1}% of the canvas's shorter side", MIN_EM_VMIN * 100.0);
        let under = if one {
            let (floor, declared) = listed[0].2;
            format!(
                "An em under {floor:.1} units ({})",
                if declared {
                    "its /TypeFloor"
                } else {
                    default.as_str()
                }
            )
        } else {
            format!(
                "An em under the floor in force (its /TypeFloor where it declares one, else {default})"
            )
        };
        // A declared floor may be above 3% (a screen read across a room).
        let larger = if listed.iter().any(|(_, _, (_, declared))| *declared) {
            "set it larger (to the floor or over)"
        } else {
            "set it larger (3% of the shorter side reads well)"
        };
        warnings.push(format!(
            "type too small to read on a {}x{} canvas: {}{}. {under} cannot be read in the film; {larger} or leave it out. Type meant as texture (a miniature, a device's labels) is declared with `/TypeFloor size` in `animation`, the smallest em the movie means to draw, or `/TypeFloor [t0 t1 size]` for spans of seconds",
            meta.width,
            meta.height,
            named.join(", "),
            if list.len() > LIST {
                format!(", and {} more", list.len() - LIST)
            } else {
                String::new()
            },
        ));
    }
    warnings
}
