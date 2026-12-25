//! Whether a change `check` takes for a pop is text on the move (#756).
//!
//! A large line that rises into a mask (`/mask-up`) uncovers an accent, or
//! the foot of a letter, in one pair of frames: its tile spikes as a pop
//! does. The text each frame drew says where every string was, so the pixels
//! can be asked: they are the letters' own, moved as the letters moved, or
//! something else came or went there.

use psanim::DrawnText;

use crate::scan::Cached;

/// The frame's size in pixels, and the canvas units of one.
pub struct Look {
    pub w: usize,
    pub h: usize,
    pub unit: f64,
    pub canvas_h: f64,
}

/// A stretch of pixels: `x0..x1` by `y0..y1`, y down.
pub type Tile = [usize; 4];

/// Pixels a string moves in a frame, at least, to be on the move.
const LEAST: f64 = 0.5;
/// How much slower it may be in the next pair, as a spike is a change this
/// many times those either side: a string that jumps and rests is a pop.
const SLOWER: f64 = 4.0;
/// Of the tiles under a string that was not there before, the part that may
/// change: one that comes out of a mask shows an edge, one that pops shows
/// whole.
const SHOWN: f64 = 0.4;
/// How far a string may go in a frame and be found again, in ems.
const NEAR: f64 = 0.5;
/// How far above its face's ascent an accent may stand, in ems.
const ACCENT: f64 = 0.25;

/// A string on its way: how far it goes in pixels from the first frame to
/// the second (none when it is not in the first), and from the second on.
struct Way {
    area: [f64; 4],
    came: Option<(f64, f64)>,
    goes: (f64, f64),
}

impl Look {
    /// Where a string's ink may be, in pixels, `[x0, y0, x1, y1]` with y
    /// down: its box, and above it the room an accent on a capital takes in
    /// some faces.
    fn area(&self, t: &DrawnText) -> [f64; 4] {
        let [x0, y0, x1, y1] = t.bbox;
        let y1 = y1 + ACCENT * t.size;
        let (u, h) = (self.unit, self.canvas_h);
        [x0 / u, (h - y1) / u, x1 / u, (h - y0) / u]
    }

    /// How far `t` is from the nearest string of `frame` that reads the same
    /// at the same size, in pixels: none further than [`NEAR`], which would
    /// be the same letter elsewhere in the line.
    fn to(&self, t: &DrawnText, frame: &Cached) -> Option<(f64, f64)> {
        let here = self.area(t);
        let same = |o: &&DrawnText| o.text == t.text && (o.size - t.size).abs() <= 0.01 * t.size;
        let by = |o: &DrawnText| {
            let there = self.area(o);
            (there[0] - here[0], there[1] - here[1])
        };
        frame
            .text
            .iter()
            .filter(same)
            .map(by)
            .filter(|d| d.0.hypot(d.1) * self.unit <= NEAR * t.size)
            .min_by(|a, b| a.0.hypot(a.1).total_cmp(&b.0.hypot(b.1)))
    }

    /// Whether what changes in `tile` between `a` and `b`, by `change`, is
    /// text on the move: each pixel that differs is found again where the
    /// text went, `a`'s in `b` and `b`'s in `c`. The three frames follow each
    /// other, forwards for text that comes out of a mask and backwards for
    /// text that goes into one, so that no pixel looked for is covered.
    /// `shown` says how much of an area changes between `a` and `b`.
    pub fn explains(
        &self,
        [a, b, c]: [&Cached; 3],
        tile: Tile,
        change: f32,
        shown: impl Fn([f64; 4]) -> f64,
    ) -> bool {
        let [x0, y0, x1, y1] = tile;
        let ways: Vec<Way> = b
            .text
            .iter()
            .filter_map(|t| {
                let area = self.area(t);
                let over = area[0] < x1 as f64
                    && area[2] > x0 as f64
                    && area[1] < y1 as f64
                    && area[3] > y0 as f64;
                if !over {
                    return None;
                }
                let goes = self.to(t, c)?;
                let came = self.to(t, a).map(|(x, y)| (-x, -y));
                let far = |d: (f64, f64)| d.0.hypot(d.1);
                let on_its_way = far(goes) >= LEAST
                    && match came {
                        Some(d) => {
                            far(d) >= LEAST
                                && far(goes) * SLOWER >= far(d)
                                && d.0 * goes.0 + d.1 * goes.1 > 0.0
                        }
                        None => shown(area) <= SHOWN && even(self, a, tile, area),
                    };
                on_its_way.then_some(Way { area, came, goes })
            })
            .collect();
        if ways.is_empty() {
            return false;
        }
        let mut left = 0.0;
        for y in y0..y1 {
            for x in x0..x1 {
                if self.differ(a, b, (x, y), (0.0, 0.0)) == 0.0 {
                    continue;
                }
                let unexplained = |way: &Way| {
                    let [ax, ay, bx, by] = way.area;
                    let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                    if px < ax - 1.0 || px > bx + 1.0 || py < ay - 1.0 || py > by + 1.0 {
                        return f64::INFINITY;
                    }
                    let before = way.came.map_or(0.0, |d| self.differ(a, b, (x, y), d));
                    before.max(self.differ(b, c, (x, y), way.goes))
                };
                let least = ways.iter().map(unexplained).fold(f64::INFINITY, f64::min);
                left += least.min(self.differ(a, b, (x, y), (0.0, 0.0)));
            }
        }
        // As `raster::tile_differences` counts: over four channels.
        left / ((x1 - x0) * (y1 - y0)) as f64 <= f64::from(change) / SLOWER
    }

    /// How much the pixel at `at` in `from` differs from the one `by` away
    /// in `to`, read between pixels: 0 to 1, over four channels.
    fn differ(&self, from: &Cached, to: &Cached, at: (usize, usize), by: (f64, f64)) -> f64 {
        let (x, y) = (at.0 as f64 + by.0, at.1 as f64 + by.1);
        let (x, y) = (
            x.clamp(0.0, (self.w - 1) as f64),
            y.clamp(0.0, (self.h - 1) as f64),
        );
        let (fx, fy) = (x.fract(), y.fract());
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let px =
            |f: &Cached, x: usize, y: usize, k: usize| f64::from(f.flat[(y * self.w + x) * 4 + k]);
        let sum: f64 = (0..4)
            .map(|k| {
                let top = px(to, x0, y0, k) * (1.0 - fx) + px(to, x1, y0, k) * fx;
                let foot = px(to, x0, y1, k) * (1.0 - fx) + px(to, x1, y1, k) * fx;
                (top * (1.0 - fy) + foot * fy - px(from, at.0, at.1, k)).abs()
            })
            .sum();
        sum / (4.0 * 255.0)
    }
}

/// Whether nothing shows in the part of `tile` within `area`: one colour, or
/// nearly.
fn even(look: &Look, frame: &Cached, [x0, y0, x1, y1]: Tile, area: [f64; 4]) -> bool {
    let (x0, y0) = (
        x0.max(area[0].ceil() as usize),
        y0.max(area[1].ceil() as usize),
    );
    let (x1, y1) = (x1.min(area[2] as usize), y1.min(area[3] as usize));
    (0..3).all(|k| {
        let of = |y: usize| (x0..x1).map(move |x| frame.flat[(y * look.w + x) * 4 + k]);
        let (lo, hi) = (y0..y1)
            .flat_map(of)
            .fold((255, 0), |(lo, hi), v| (v.min(lo), v.max(hi)));
        hi <= lo || hi - lo <= 24
    })
}
