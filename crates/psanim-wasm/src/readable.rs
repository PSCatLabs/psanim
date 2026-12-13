//! The text a frame draws, as a screen reader should hear it (#78).
//!
//! The engine records every string a frame shows, with its box
//! ([`psanim::Movie::frame_text`]). Much of it is words a page could read
//! out: a stat's title and number, a chat's messages, a chart's labels.
//! Some of it is not: a split-flap board or an odometer draws its
//! characters one by one, stacked and overprinted, and clipped to their
//! windows (the record does not apply the clip). This keeps the first kind
//! and refuses the second, so a host reads out words or nothing, never a
//! jumble.

use psanim::DrawnText;

/// More strings than this in one frame is a picture made of characters
/// (an odometer's wheels), not text to read.
pub const MAX_STRINGS: usize = 160;
/// More strings of one character than this, and more than half of them,
/// are characters set one by one as a picture.
pub const MAX_SINGLES: usize = 8;
/// The most bytes of text given (cut at a character).
pub const MAX_BYTES: usize = 1024;
/// Two boxes overlap when their common part is more than this share of
/// the smaller one.
const OVERLAP: f64 = 0.3;

/// The words of a frame of a `width` by `height` canvas whose shown text
/// is `items` (in drawing order), one space between strings: "" when it
/// drew none, or when what it drew is not text to read out.
///
/// A string of nothing but spaces, or whose box is wholly off
/// the canvas, is left out, and one drawn again on the same box (a glow or
/// a shadow under it) is read once. Where two different strings overlap,
/// the one drawn last is read (it is on top: a crossfade's new label, a
/// line typed further). More than a few such overlaps, more than
/// [`MAX_STRINGS`] strings, or mostly strings of one character (more than
/// [`MAX_SINGLES`]) means the characters are graphics: "".
pub fn readable(items: &[DrawnText], width: f64, height: f64) -> String {
    let on_canvas = |b: &[f64; 4]| b[2] > 0.0 && b[0] < width && b[3] > 0.0 && b[1] < height;
    let mut kept: Vec<(&[f64; 4], String)> = Vec::new();
    let mut overlaps = 0usize;
    for item in items {
        if item.text.trim().is_empty() || !on_canvas(&item.bbox) {
            continue;
        }
        if kept.len() >= MAX_STRINGS {
            return String::new();
        }
        let words = item.text.split_whitespace().collect::<Vec<_>>().join(" ");
        // The same words on the same box: drawn again, read once.
        if kept
            .iter()
            .any(|(b, t)| *t == words && same_box(b, &item.bbox))
        {
            continue;
        }
        // Under this one: not read.
        let before = kept.len();
        kept.retain(|(b, _)| !overlap(b, &item.bbox));
        overlaps += before - kept.len();
        kept.push((&item.bbox, words));
    }
    if overlaps > (kept.len() / 4).max(2) {
        return String::new();
    }
    // Mostly characters set one by one (a board's cells, a wheel's digits,
    // a dial's numerals): a picture, not words.
    let singles = kept.iter().filter(|(_, t)| t.chars().count() == 1).count();
    if singles > MAX_SINGLES && singles * 2 > kept.len() {
        return String::new();
    }
    let mut out = String::new();
    for (_, words) in kept {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&words);
        if out.len() > MAX_BYTES {
            let mut cut = MAX_BYTES;
            while !out.is_char_boundary(cut) {
                cut -= 1;
            }
            out.truncate(cut);
            break;
        }
    }
    out
}

fn same_box(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.5)
}

fn overlap(a: &[f64; 4], b: &[f64; 4]) -> bool {
    let w = a[2].min(b[2]) - a[0].max(b[0]);
    let h = a[3].min(b[3]) - a[1].max(b[1]);
    if w <= 0.0 || h <= 0.0 {
        return false;
    }
    let area = |r: &[f64; 4]| (r[2] - r[0]) * (r[3] - r[1]);
    w * h > OVERLAP * area(a).min(area(b))
}

#[cfg(test)]
mod tests {
    use super::readable;
    use psanim::{DrawnText, Movie, Options, catalog};

    fn item(text: &str, bbox: [f64; 4]) -> DrawnText {
        DrawnText {
            text: text.into(),
            font: "Helvetica".into(),
            size: 10.0,
            bbox,
        }
    }

    #[test]
    fn strings_are_read_in_drawing_order_once_each() {
        let items = [
            item("Requests  /\ts", [0.0, 80.0, 60.0, 90.0]),
            item("3,180", [0.0, 60.0, 30.0, 70.0]),
            item("3,180", [0.2, 60.1, 30.2, 70.1]), // a glow drawn under it again
            item("%", [32.0, 60.0, 40.0, 70.0]),    // a unit drawn on its own is read
            item("   ", [0.0, 0.0, 10.0, 10.0]),
            item("off", [120.0, 0.0, 140.0, 10.0]), // past the right edge
            item("Delivered", [40.0, 20.0, 80.0, 30.0]),
            item("Read", [50.0, 20.0, 70.0, 30.0]), // fades in over it
        ];
        assert_eq!(readable(&items, 100.0, 100.0), "Requests / s 3,180 % Read");
        assert_eq!(readable(&[], 100.0, 100.0), "");
    }

    #[test]
    fn characters_used_as_graphics_are_refused() {
        // Overprinted: a line typed on, each step drawn over the last.
        let ghosts: Vec<_> = ["ls", "ls -l", "ls -la", "ls -la /v"]
            .iter()
            .map(|t| item(t, [0.0, 0.0, 40.0, 10.0]))
            .collect();
        assert_eq!(readable(&ghosts, 100.0, 100.0), "");
        // One character a string, many of them.
        let cells: Vec<_> = "ALDERBURY"
            .chars()
            .enumerate()
            .map(|(k, c)| {
                item(
                    &c.to_string(),
                    [k as f64 * 10.0, 0.0, k as f64 * 10.0 + 8.0, 10.0],
                )
            })
            .collect();
        assert_eq!(readable(&cells, 100.0, 100.0), "");
        assert_eq!(readable(&cells[..8], 100.0, 100.0), "A L D E R B U R");
        // Too many strings.
        let many: Vec<_> = (0..=super::MAX_STRINGS)
            .map(|k| item("word", [0.0, k as f64 * 0.5, 4.0, k as f64 * 0.5 + 0.4]))
            .collect();
        assert_eq!(readable(&many, 100.0, 1000.0), "");
    }

    #[test]
    fn a_long_text_is_cut_at_a_character() {
        let long = "é".repeat(800);
        let got = readable(&[item(&long, [0.0, 0.0, 50.0, 10.0])], 100.0, 100.0);
        assert!(got.len() <= super::MAX_BYTES && got.len() > super::MAX_BYTES - 2);
        assert!(got.chars().all(|c| c == 'é'));
    }

    /// The catalog, frame by frame: words where it draws words, nothing
    /// where it draws characters as a picture or no text at all (#78).
    #[test]
    fn the_catalogs_text_reads_as_words_or_not_at_all() {
        let words = [
            "chat",
            "confetti",
            "counter",
            "credits",
            "dashboard",
            "dotmatrix",
            "gauge",
            "horizon",
            "pipeline",
            "progress",
            "stat",
            "status",
            "testdots",
            "timeseries",
            "titlecard",
        ];
        let none = [
            "automaton",
            "clock-analog",
            "clock-digital",
            "clock-ledsign",
            "clock-morph",
            "crawl",
            "dancers",
            "eyes",
            "fire",
            "ledmatrix",
            "odometer",
            "spinner",
            "splitflap",
            "turing",
            "twiddle",
        ];
        for (name, _) in catalog::CATALOG {
            let mut m = Movie::load(catalog::source(name).unwrap(), &Options::default()).unwrap();
            m.set_text_check(true);
            let meta = m.meta().clone();
            let (w, h) = (f64::from(meta.width), f64::from(meta.height));
            let read: Vec<String> = (1..8)
                .map(|k| {
                    m.render_at(meta.duration * (f64::from(k) + 0.5) / 8.0)
                        .unwrap();
                    readable(&m.frame_text(), w, h)
                })
                .collect();
            if words.contains(name) {
                assert!(read.iter().all(|t| !t.is_empty()), "{name}: {read:?}");
            } else if none.contains(name) {
                assert!(read.iter().all(String::is_empty), "{name}: {read:?}");
            }
        }
    }
}
