//! The native half of `pkphysics`: balls that fall, bounce off pins and
//! walls, knock into each other, come to rest and drop into pockets.
//!
//! Nothing here keeps a simulation between calls. A world's moving state
//! (its balls, the time it has run, the remainder of a step) lives in a
//! PostScript dictionary the movie keeps, so the engine's own `save` and
//! `restore` checkpoint it, roll it back for a seek and keep a frame from
//! changing it, as they do any state a `step` keeps. What is kept here is
//! the world's fixed part, compiled once ([`Statics`]): its pins, walls and
//! pockets, a grid over them, and its rules. It never changes after it is
//! made, and it is found again by its contents, so a rollback to before
//! the world was made, and the world made again, finds the same one.
//!
//! The step is deterministic with plain `f64`: it uses only `+ - * /` and
//! `sqrt`, which IEEE 754 rounds the same everywhere, never a fused
//! multiply-add or a library function, and it visits balls, pins and pairs
//! in a fixed order. So the same world, the same balls and the same steps
//! give the same bits natively and in the browser engine.

use std::rc::Rc;

use pscat::host::Value;
use pscat::{Interp, PsError};

use crate::ops::{Shared, fail, reg};

/// The most worlds one movie may make: they are meant to be made in setup.
pub const MAX_WORLDS: usize = 64;
/// The most world time one `worldstep` runs, seconds. Time beyond it is
/// dropped.
pub const MAX_SECONDS_PER_CALL: f64 = 1.0;
/// The most pieces a step is cut into so that no ball moves more than
/// half its radius in one piece (no tunnelling through a thin wall).
const MAX_PIECES: usize = 64;
/// Contact passes per piece: two settle a stack far better than one.
const PASSES: usize = 2;
/// The most balls, pins, walls or pockets a world may have.
pub const MAX_BODIES: usize = 4096;
/// The most entries the grid over a world's pins and walls may hold, about
/// 4 MB: pins and walls that overlap over and over (thousands of huge
/// coincident pins) are refused before the grid is built.
pub const MAX_GRID_ENTRIES: usize = 1 << 20;
/// What a ball record holds: x y vx vy id rest.
pub const BALL_FIELDS: usize = 6;
/// How fast a rolling ball slows, a second: from 100 to 12 canvas units a
/// second in about 1.4 s on a floor.
const ROLL_DRAG: f64 = 1.5;
/// How far apart, as a share of the radius, two balls' surfaces may be and
/// still touch for waking: settled neighbours sit about a diameter apart.
/// Also how far off straight up, or level, still counts as straight, or level.
const WAKE_SLOP: f64 = 0.1;
/// A contact whose approach is shallower than this (normal speed over
/// tangential speed) does not bounce off a wall: a ball running along a
/// rail made of segments passes their joints without hopping.
const GRAZE: f64 = 0.27;

/// A world's rules.
#[derive(Clone, Debug, PartialEq)]
pub struct Rules {
    pub gravity: (f64, f64),
    pub radius: f64,
    pub restitution: f64,
    pub friction: f64,
    /// The fixed step, seconds.
    pub step: f64,
    pub max_balls: usize,
    /// The least approach speed that counts as a hit (an event).
    pub hit_speed: f64,
    /// A ball slower than this, touching something, for `sleep_time`
    /// seconds, is asleep: it is no longer moved and holds still.
    pub sleep_speed: f64,
    pub sleep_time: f64,
    /// A sleeping ball struck faster than this wakes.
    pub wake_speed: f64,
    /// Balls whose centre leaves it are lost: x y w h.
    pub bounds: Option<[f64; 4]>,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules {
            gravity: (0.0, -980.0),
            radius: 5.0,
            restitution: 0.5,
            friction: 0.1,
            step: 1.0 / 240.0,
            max_balls: 256,
            hit_speed: 40.0,
            sleep_speed: 12.0,
            sleep_time: 0.4,
            wake_speed: 80.0,
            bounds: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pin {
    pub x: f64,
    pub y: f64,
    pub r: f64,
    /// Speed added outward on a hit: a bumper.
    pub kick: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Seg {
    pub ax: f64,
    pub ay: f64,
    pub bx: f64,
    pub by: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pocket {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// A sensor (`[x y w h /pass]`): it counts a ball that enters and lets
    /// it go on.
    pub pass: bool,
}

impl Pocket {
    /// Whether the move from `a` to `b` touches the box, edges included
    /// (Liang and Barsky's clip): a ball fast enough to step over a thin
    /// pocket in one piece still enters it. A move of no length is the
    /// test of the point.
    #[cfg(test)]
    fn crossed(&self, a: (f64, f64), b: (f64, f64)) -> bool {
        self.entry(a, b).is_some()
    }

    /// How far along the move from `a` to `b` (0 to 1) it first touches
    /// the box, if it does: 0 when `a` is in it.
    fn entry(&self, a: (f64, f64), b: (f64, f64)) -> Option<f64> {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
        for (pk, qk) in [
            (-dx, a.0 - self.x),
            (dx, self.x + self.w - a.0),
            (-dy, a.1 - self.y),
            (dy, self.y + self.h - a.1),
        ] {
            if pk == 0.0 {
                if qk < 0.0 {
                    return None;
                }
            } else {
                let r = qk / pk;
                if pk < 0.0 {
                    if r > t1 {
                        return None;
                    }
                    t0 = t0.max(r);
                } else {
                    if r < t0 {
                        return None;
                    }
                    t1 = t1.min(r);
                }
            }
        }
        Some(t0)
    }

    /// Whether the point is in the box, edges included.
    fn holds(&self, x: f64, y: f64) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

/// A uniform grid over the pins and walls, each listed in every cell its
/// box (grown by a ball's radius) touches, so a ball asks only the cell its
/// centre is in.
#[derive(Clone, Debug, Default)]
struct Grid {
    x0: f64,
    y0: f64,
    cell: f64,
    cols: usize,
    rows: usize,
    /// Per cell: pins as their index, walls as `pins + index`.
    cells: Vec<Vec<u32>>,
}

impl Grid {
    fn cell_of(&self, x: f64, y: f64) -> Option<usize> {
        if self.cols == 0 {
            return None;
        }
        let cx = ((x - self.x0) / self.cell).floor();
        let cy = ((y - self.y0) / self.cell).floor();
        if !(cx >= 0.0 && cy >= 0.0 && cx < self.cols as f64 && cy < self.rows as f64) {
            return None;
        }
        Some(cy as usize * self.cols + cx as usize)
    }

    /// The cells the line from `a` to `b` passes through, row by row, with
    /// what is off the grid left out: none on a world so large that its
    /// numbers overflow, as in [`Grid::cell_of`].
    fn cells_along(&self, a: (f64, f64), b: (f64, f64)) -> impl Iterator<Item = usize> + use<> {
        let unit = |p: (f64, f64)| ((p.0 - self.x0) / self.cell, (p.1 - self.y0) / self.cell);
        let (a, b) = (unit(a), unit(b));
        // The whole cells from `lo` to `hi`, of `n`; none if they miss them.
        let span = |lo: f64, hi: f64, n: usize| {
            let (lo, hi) = (lo.floor().max(0.0), hi.floor().min(n as f64 - 1.0));
            if lo <= hi {
                lo as usize..hi as usize + 1
            } else {
                0..0
            }
        };
        let finite = [a.0, a.1, b.0, b.1].iter().all(|v| v.is_finite());
        let (cols, rows) = (self.cols, if finite { self.rows } else { 0 });
        let (lo, hi) = (a.1.min(b.1), a.1.max(b.1));
        span(lo, hi, rows).flat_map(move |r| {
            // Where the line is along x as it enters and leaves the row.
            let at = |y: f64| a.0 + (y.max(lo).min(hi) - a.1) / (b.1 - a.1) * (b.0 - a.0);
            let (p, q) = if a.1 == b.1 {
                (a.0, b.0)
            } else {
                (at(r as f64), at(r as f64 + 1.0))
            };
            span(p.min(q), p.max(q), cols).map(move |c| r * cols + c)
        })
    }
}

/// A world's fixed part.
#[derive(Clone, Debug)]
pub struct Statics {
    pub rules: Rules,
    pub pins: Vec<Pin>,
    pub segs: Vec<Seg>,
    pub pockets: Vec<Pocket>,
    grid: Grid,
    /// A fingerprint of all of the above, to find the world again.
    pub key: u64,
}

/// A moving ball.
#[derive(Clone, Debug, PartialEq)]
pub struct Ball {
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub id: i64,
    /// Seconds it has been slow and touching something.
    pub rest: f64,
}

/// What happened in a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A ball hit a pin (index: the pin).
    Pin = 0,
    /// A ball dropped into a pocket and was taken out (index: the pocket).
    Pocket = 1,
    /// A ball left the bounds and was taken out (index: -1).
    Lost = 2,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    pub kind: Kind,
    pub index: i64,
    pub ball: i64,
    /// World time at the end of the fixed step it happened in.
    pub time: f64,
}

fn number(v: &Value, what: &str) -> Result<f64, String> {
    match v.as_f64() {
        Some(x) if x.is_finite() => Ok(x),
        Some(_) => Err(format!("{what} must be a finite number")),
        None => Err(format!("{what} must be a number")),
    }
}

fn numbers(v: &Value, what: &str) -> Result<Vec<f64>, String> {
    let items = v
        .as_array()
        .ok_or_else(|| format!("{what} must be an array of numbers"))?;
    items
        .iter()
        .enumerate()
        .map(|(k, x)| number(x, &format!("{what} element {k}")))
        .collect()
}

fn list<'a>(v: &'a Value, what: &str) -> Result<&'a [Value], String> {
    let items = v
        .as_array()
        .ok_or_else(|| format!("{what} must be an array of arrays"))?;
    if items.len() > MAX_BODIES {
        return Err(format!("{what}: at most {MAX_BODIES}"));
    }
    Ok(items)
}

fn positive(x: f64, what: &str) -> Result<f64, String> {
    if x > 0.0 {
        Ok(x)
    } else {
        Err(format!("{what} must be more than 0"))
    }
}

fn at_least_zero(x: f64, what: &str) -> Result<f64, String> {
    if x >= 0.0 {
        Ok(x)
    } else {
        Err(format!("{what} must not be negative"))
    }
}

const KEYS: &[&str] = &[
    "Pins",
    "Walls",
    "Pockets",
    "Bounds",
    "Gravity",
    "Radius",
    "Restitution",
    "Friction",
    "Step",
    "MaxBalls",
    "HitSpeed",
    "SleepSpeed",
    "SleepTime",
    "WakeSpeed",
];

impl Statics {
    /// Compile a `worldnew` dictionary.
    pub fn from_spec(spec: &Value) -> Result<Statics, String> {
        let Value::Dict(entries) = spec else {
            return Err("worldnew takes a dictionary: << /Pins [[x y r] ...] /Walls [[x0 y0 x1 y1 ...] ...] /Pockets [[x y w h] ...] >> worldnew".into());
        };
        for (k, _) in entries {
            if !KEYS.contains(&k.as_str()) {
                return Err(format!(
                    "worldnew has no /{k}. It takes {}",
                    KEYS.iter()
                        .map(|k| format!("/{k}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                ));
            }
        }
        let mut rules = Rules::default();
        if let Some(g) = spec.get("Gravity") {
            match numbers(g, "/Gravity")?.as_slice() {
                [gx, gy] => rules.gravity = (*gx, *gy),
                _ => return Err("/Gravity is [gx gy], canvas units a second squared".into()),
            }
        }
        let num = |key: &str| spec.get(key).map(|v| number(v, &format!("/{key}")));
        if let Some(r) = num("Radius") {
            rules.radius = positive(r?, "/Radius")?;
        }
        if let Some(e) = num("Restitution") {
            rules.restitution = at_least_zero(e?, "/Restitution")?;
            if rules.restitution > 1.0 {
                return Err("/Restitution is 0 (no bounce) to 1 (no loss); for a pin that throws balls off, give it a kick: [x y r kick]".into());
            }
        }
        if let Some(f) = num("Friction") {
            rules.friction = at_least_zero(f?, "/Friction")?;
        }
        if let Some(h) = num("Step") {
            let h = positive(h?, "/Step")?;
            if !(1.0 / 2000.0..=1.0 / 30.0).contains(&h) {
                return Err("/Step is the fixed step in seconds, from 1/2000 to 1/30".into());
            }
            rules.step = h;
        }
        if let Some(n) = num("MaxBalls") {
            let n = n?;
            if !(n >= 1.0 && n <= MAX_BODIES as f64) {
                return Err(format!("/MaxBalls is from 1 to {MAX_BODIES}"));
            }
            rules.max_balls = n as usize;
        }
        if let Some(s) = num("HitSpeed") {
            rules.hit_speed = at_least_zero(s?, "/HitSpeed")?;
        }
        if let Some(s) = num("SleepSpeed") {
            rules.sleep_speed = at_least_zero(s?, "/SleepSpeed")?;
        }
        if let Some(s) = num("SleepTime") {
            rules.sleep_time = positive(s?, "/SleepTime")?;
        }
        if let Some(s) = num("WakeSpeed") {
            rules.wake_speed = at_least_zero(s?, "/WakeSpeed")?;
        }
        if let Some(b) = spec.get("Bounds") {
            match numbers(b, "/Bounds")?.as_slice() {
                [x, y, w, h] if *w > 0.0 && *h > 0.0 => rules.bounds = Some([*x, *y, *w, *h]),
                _ => return Err("/Bounds is a box [x y w h] with some width and height".into()),
            }
        }
        let mut pins = Vec::new();
        if let Some(v) = spec.get("Pins") {
            for (k, p) in list(v, "/Pins")?.iter().enumerate() {
                let what = format!("/Pins entry {k}");
                match numbers(p, &what)?.as_slice() {
                    [x, y, r] => pins.push(Pin {
                        x: *x,
                        y: *y,
                        r: positive(*r, &format!("{what}'s radius"))?,
                        kick: 0.0,
                    }),
                    [x, y, r, kick] => pins.push(Pin {
                        x: *x,
                        y: *y,
                        r: positive(*r, &format!("{what}'s radius"))?,
                        kick: at_least_zero(*kick, &format!("{what}'s kick"))?,
                    }),
                    _ => return Err(format!("{what} is [x y r], or [x y r kick] for a bumper")),
                }
            }
        }
        let mut segs = Vec::new();
        if let Some(v) = spec.get("Walls") {
            for (k, w) in list(v, "/Walls")?.iter().enumerate() {
                let what = format!("/Walls entry {k}");
                let pts = numbers(w, &what)?;
                if pts.len() < 4 || pts.len() % 2 != 0 {
                    return Err(format!(
                        "{what} is a line through points, [x0 y0 x1 y1 ...]: two points or more"
                    ));
                }
                for p in pts.windows(4).step_by(2) {
                    segs.push(Seg {
                        ax: p[0],
                        ay: p[1],
                        bx: p[2],
                        by: p[3],
                    });
                }
            }
            if segs.len() > MAX_BODIES {
                return Err(format!("/Walls: at most {MAX_BODIES} segments in all"));
            }
        }
        let mut pockets = Vec::new();
        if let Some(v) = spec.get("Pockets") {
            for (k, p) in list(v, "/Pockets")?.iter().enumerate() {
                let what = format!("/Pockets entry {k}");
                let bad = || {
                    format!(
                        "{what} is a box [x y w h] with some width and height, or [x y w h /pass] for one that counts a ball and lets it through"
                    )
                };
                let (bx, pass) = match p.as_array() {
                    Some([a @ .., Value::Name(n)]) if n == "pass" => {
                        (Value::Array(a.to_vec()), true)
                    }
                    Some([.., Value::Name(_)]) => return Err(bad()),
                    _ => (p.clone(), false),
                };
                match numbers(&bx, &what)?.as_slice() {
                    [x, y, w, h] if *w > 0.0 && *h > 0.0 => pockets.push(Pocket {
                        x: *x,
                        y: *y,
                        w: *w,
                        h: *h,
                        pass,
                    }),
                    _ => {
                        return Err(bad());
                    }
                }
            }
        }
        let grid = build_grid(&pins, &segs, rules.radius)?;
        let mut s = Statics {
            rules,
            pins,
            segs,
            pockets,
            grid,
            key: 0,
        };
        s.key = s.fingerprint();
        Ok(s)
    }

    fn fingerprint(&self) -> u64 {
        let mut h = Fnv::default();
        let r = &self.rules;
        for x in [
            r.gravity.0,
            r.gravity.1,
            r.radius,
            r.restitution,
            r.friction,
            r.step,
            r.max_balls as f64,
            r.hit_speed,
            r.sleep_speed,
            r.sleep_time,
            r.wake_speed,
        ] {
            h.f(x);
        }
        match r.bounds {
            Some(b) => b.iter().for_each(|x| h.f(*x)),
            None => h.f(f64::NAN),
        }
        h.u(self.pins.len() as u64);
        for p in &self.pins {
            [p.x, p.y, p.r, p.kick].iter().for_each(|x| h.f(*x));
        }
        h.u(self.segs.len() as u64);
        for s in &self.segs {
            [s.ax, s.ay, s.bx, s.by].iter().for_each(|x| h.f(*x));
        }
        h.u(self.pockets.len() as u64);
        for p in &self.pockets {
            [p.x, p.y, p.w, p.h].iter().for_each(|x| h.f(*x));
            h.u(p.pass as u64);
        }
        h.0
    }

    /// Whether `other` is the same world (the fingerprint can collide).
    pub fn same(&self, other: &Statics) -> bool {
        self.key == other.key
            && self.rules == other.rules
            && self.pins == other.pins
            && self.segs == other.segs
            && self.pockets == other.pockets
    }
}

#[derive(Default)]
struct Fnv(u64);

impl Fnv {
    fn u(&mut self, v: u64) {
        if self.0 == 0 {
            self.0 = 0xcbf2_9ce4_8422_2325;
        }
        for b in v.to_le_bytes() {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    fn f(&mut self, x: f64) {
        self.u(x.to_bits());
    }
}

fn build_grid(pins: &[Pin], segs: &[Seg], radius: f64) -> Result<Grid, String> {
    // Each body's box, grown by a ball's radius.
    let mut boxes: Vec<[f64; 4]> = Vec::with_capacity(pins.len() + segs.len());
    for p in pins {
        let g = p.r + radius;
        boxes.push([p.x - g, p.y - g, p.x + g, p.y + g]);
    }
    for s in segs {
        boxes.push([
            s.ax.min(s.bx) - radius,
            s.ay.min(s.by) - radius,
            s.ax.max(s.bx) + radius,
            s.ay.max(s.by) + radius,
        ]);
    }
    if boxes.is_empty() {
        return Ok(Grid::default());
    }
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for b in &boxes {
        lo[0] = lo[0].min(b[0]);
        lo[1] = lo[1].min(b[1]);
        hi[0] = hi[0].max(b[2]);
        hi[1] = hi[1].max(b[3]);
    }
    // Cells about four ball diameters across, and no more than 256 a side.
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]);
    let cell = (radius * 8.0).max(span / 256.0);
    let cols = (((hi[0] - lo[0]) / cell).floor() as usize + 1).min(257);
    let rows = (((hi[1] - lo[1]) / cell).floor() as usize + 1).min(257);
    let clamp = |v: f64, n: usize| (v.floor().max(0.0) as usize).min(n - 1);
    // Count before allocating: each body's cells, at most.
    // A wall keeps only the cells whose centres are within
    // `0.7072 cell + radius` (under 0.84 cells, as `cell >= 8 radius`) of
    // its line: a band under 1.7 cells wide, so at most 4 cells for each
    // column and row it spans.
    let mut entries = 0usize;
    for (k, b) in boxes.iter().enumerate() {
        let w = clamp((b[2] - lo[0]) / cell, cols) - clamp((b[0] - lo[0]) / cell, cols) + 1;
        let h = clamp((b[3] - lo[1]) / cell, rows) - clamp((b[1] - lo[1]) / cell, rows) + 1;
        entries += if k < pins.len() {
            w * h
        } else {
            (w * h).min(4 * (w + h) + 4)
        };
    }
    if entries > MAX_GRID_ENTRIES {
        return Err(format!(
            "worldnew: the pins and walls overlap too much to index ({entries} cell entries, at most {MAX_GRID_ENTRIES}): make the pins smaller or fewer"
        ));
    }
    let mut cells = vec![Vec::new(); cols * rows];
    for (k, b) in boxes.iter().enumerate() {
        let c0 = clamp((b[0] - lo[0]) / cell, cols);
        let c1 = clamp((b[2] - lo[0]) / cell, cols);
        let r0 = clamp((b[1] - lo[1]) / cell, rows);
        let r1 = clamp((b[3] - lo[1]) / cell, rows);
        for r in r0..=r1 {
            for c in c0..=c1 {
                if k >= pins.len() {
                    // A long diagonal wall: only the cells near its line.
                    let s = &segs[k - pins.len()];
                    let (cx, cy) = (
                        lo[0] + (c as f64 + 0.5) * cell,
                        lo[1] + (r as f64 + 0.5) * cell,
                    );
                    let (_, _, d2) = closest_on_seg(s, cx, cy);
                    let reach = cell * 0.7072 + radius;
                    if d2 > reach * reach {
                        continue;
                    }
                }
                cells[r * cols + c].push(k as u32);
            }
        }
    }
    Ok(Grid {
        x0: lo[0],
        y0: lo[1],
        cell,
        cols,
        rows,
        cells,
    })
}

/// The point of `s` nearest (x, y), and the squared distance to it.
fn closest_on_seg(s: &Seg, x: f64, y: f64) -> (f64, f64, f64) {
    let dx = s.bx - s.ax;
    let dy = s.by - s.ay;
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((x - s.ax) * dx + (y - s.ay) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let px = s.ax + t * dx;
    let py = s.ay + t * dy;
    let ex = x - px;
    let ey = y - py;
    (px, py, ex * ex + ey * ey)
}

/// How a ball at (x, y) that was at `from` when the piece began must be
/// pushed out of wall `s`: the normal and how far. A ball pushed across
/// the wall's line in the piece (squeezed between a pin and the wall, say)
/// goes back to the side it came from, so nothing passes through a wall.
fn wall_contact(s: &Seg, x: f64, y: f64, from: (f64, f64), radius: f64) -> Option<(f64, f64, f64)> {
    let dx = s.bx - s.ax;
    let dy = s.by - s.ay;
    let len2 = dx * dx + dy * dy;
    if len2 > 0.0 {
        let side0 = dx * (from.1 - s.ay) - dy * (from.0 - s.ax);
        let side1 = dx * (y - s.ay) - dy * (x - s.ax);
        let t = ((x - s.ax) * dx + (y - s.ay) * dy) / len2;
        if side0 * side1 < 0.0 && t > 0.0 && t < 1.0 {
            let len = len2.sqrt();
            let k = if side0 > 0.0 { 1.0 } else { -1.0 };
            let (nx, ny) = (-dy / len * k, dx / len * k);
            // How far behind the line it is, plus a radius.
            let behind = -(nx * (x - s.ax) + ny * (y - s.ay));
            return Some((nx, ny, behind + radius));
        }
    }
    let (px, py, d2) = closest_on_seg(s, x, y);
    if d2 >= radius * radius {
        return None;
    }
    let d = d2.sqrt();
    let (nx, ny) = if d > 0.0 {
        ((x - px) / d, (y - py) / d)
    } else if len2 > 0.0 {
        let len = len2.sqrt();
        (-dy / len, dx / len)
    } else {
        (0.0, 1.0)
    };
    Some((nx, ny, radius - d))
}

/// What a step did, besides moving the balls.
#[derive(Debug, Default)]
pub struct Outcome {
    pub events: Vec<Event>,
    /// Contact tests done, for the budgets.
    pub work: u64,
}

/// Advance `balls` by `dt` seconds of world time in fixed steps, carrying
/// the part of a step left over in `lag` and the world's clock in `time`.
///
/// `charge` is told of each fixed step's contact tests as it goes, so the
/// interpreter's budgets and the host's stop flag can end a long call.
pub fn advance<E>(
    st: &Statics,
    balls: &mut Vec<Ball>,
    lag: &mut f64,
    time: &mut f64,
    dt: f64,
    mut charge: impl FnMut(u64) -> Result<(), E>,
) -> Result<Outcome, E> {
    let h = st.rules.step;
    let mut out = Outcome::default();
    let total = *lag + dt.max(0.0);
    // Whole steps in `total`, forgiving the last bit of rounding so that
    // a tick of exactly k steps runs k of them.
    let mut n = (total / h + 1e-9).floor();
    if n < 0.0 {
        n = 0.0;
    }
    let steps = (n as usize).min((MAX_SECONDS_PER_CALL / h).ceil() as usize);
    *lag = if steps as f64 == n {
        (total - n * h).max(0.0)
    } else {
        0.0
    };
    for _ in 0..steps {
        *time += h;
        fixed_step(st, balls, *time, &mut out, &mut charge)?;
    }
    Ok(out)
}

/// One fixed step, cut into pieces; `charge` is told of each piece's work.
fn fixed_step<E>(
    st: &Statics,
    balls: &mut Vec<Ball>,
    time: f64,
    out: &mut Outcome,
    charge: &mut impl FnMut(u64) -> Result<(), E>,
) -> Result<(), E> {
    let r = &st.rules;
    let h = r.step;
    // Cut the step so no ball moves more than half its radius a piece.
    let mut fastest2: f64 = 0.0;
    for b in balls.iter() {
        if b.rest < r.sleep_time {
            let vx = b.vx + r.gravity.0 * h;
            let vy = b.vy + r.gravity.1 * h;
            fastest2 = fastest2.max(vx * vx + vy * vy);
        }
    }
    let reach = r.radius * 0.5;
    let pieces = ((fastest2.sqrt() * h) / reach).ceil().max(1.0);
    let pieces = (pieces as usize).min(MAX_PIECES);
    let hs = h / pieces as f64;
    // Past the cut, a ball is slowed to what the cut allows.
    let vmax = reach / hs;
    let rest_speed = 2.0 * (r.gravity.0 * r.gravity.0 + r.gravity.1 * r.gravity.1).sqrt() * h;
    // A ball resting on something rolls: no friction holds it on a slope
    // (it rolls off the top of a pin), and rolling slows it a little.
    let feel = Feel {
        rest_speed,
        roll: (ROLL_DRAG * hs).min(1.0),
        time,
    };
    let mut order: Vec<usize> = Vec::with_capacity(balls.len());
    let mut touched = vec![false; balls.len()];
    let mut from: Vec<(f64, f64)> = Vec::with_capacity(balls.len());
    let mut gone_at: Vec<(f64, f64)> = Vec::new();
    let mut woke: Vec<usize> = Vec::new();
    for _ in 0..pieces {
        let before = out.work;
        from.clear();
        from.extend(balls.iter().map(|b| (b.x, b.y)));
        for b in balls.iter_mut() {
            if b.rest >= r.sleep_time {
                continue;
            }
            b.vx += r.gravity.0 * hs;
            b.vy += r.gravity.1 * hs;
            let s2 = b.vx * b.vx + b.vy * b.vy;
            if s2 > vmax * vmax {
                let k = vmax / s2.sqrt();
                b.vx *= k;
                b.vy *= k;
            }
            b.x += b.vx * hs;
            b.y += b.vy * hs;
        }
        touched.iter_mut().for_each(|t| *t = false);
        // Pins and walls, then balls, twice; then pins and walls once more,
        // so a ball another pushed into a wall ends the piece outside it.
        for pass in 0..=PASSES {
            for (k, b) in balls.iter_mut().enumerate() {
                if b.rest >= r.sleep_time {
                    continue;
                }
                if statics_contacts(st, b, from[k], &feel, out) {
                    touched[k] = true;
                }
            }
            if pass < PASSES {
                ball_contacts(st, balls, &mut order, &mut touched, &feel, &mut woke, out);
                wake_above(st, balls, &mut order, &mut woke, out);
            }
        }
        // However hard a heap pushed, no centre crosses a wall in a piece:
        // one that did goes back to where the piece began.
        for (k, b) in balls.iter_mut().enumerate() {
            if b.rest < r.sleep_time && hold_back(st, b, from[k], out) {
                touched[k] = true;
            }
        }
        wake_let_go(st, balls, &from, &mut order, &mut woke, out);
        // Pockets and bounds take balls out.
        let mut keep = 0;
        for k in 0..balls.len() {
            let b = &balls[k];
            let mut gone = None;
            if b.rest < r.sleep_time {
                out.work += 2 * st.pockets.len() as u64;
                // Along the move, in the order it meets them: the first
                // pocket that takes the ball (ties: the lower index), and
                // the sensors it enters up to then, each counted if the
                // ball was outside it when the piece began.
                let (a, z) = (from[k], (b.x, b.y));
                let mut taken: Option<(f64, usize)> = None;
                for (p, pocket) in st.pockets.iter().enumerate() {
                    if !pocket.pass
                        && let Some(t) = pocket.entry(a, z)
                        && taken.is_none_or(|(first, _)| t < first)
                    {
                        taken = Some((t, p));
                    }
                }
                let until = taken.map_or(f64::INFINITY, |(t, _)| t);
                let mut sensed: Vec<(f64, usize)> = Vec::new();
                for (p, pocket) in st.pockets.iter().enumerate() {
                    if pocket.pass
                        && let Some(t) = pocket.entry(a, z)
                        && t <= until
                        && !pocket.holds(a.0, a.1)
                    {
                        sensed.push((t, p));
                    }
                }
                sensed.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
                for (_, p) in sensed {
                    out.events.push(Event {
                        kind: Kind::Pocket,
                        index: p as i64,
                        ball: b.id,
                        time,
                    });
                }
                if let Some((_, p)) = taken {
                    gone = Some((Kind::Pocket, p as i64));
                } else if let Some([x, y, w, hh]) = r.bounds
                    && !(b.x >= x && b.x <= x + w && b.y >= y && b.y <= y + hh)
                {
                    gone = Some((Kind::Lost, -1));
                }
            }
            match gone {
                Some((kind, index)) => {
                    // What it held up must fall.
                    gone_at.push(from[k]);
                    gone_at.push((b.x, b.y));
                    out.events.push(Event {
                        kind,
                        index,
                        ball: b.id,
                        time,
                    });
                }
                None => {
                    balls.swap(keep, k);
                    touched.swap(keep, k);
                    from.swap(keep, k);
                    keep += 1;
                }
            }
        }
        balls.truncate(keep);
        touched.truncate(keep);
        from.truncate(keep);
        wake_touching(st, balls, &mut order, &mut gone_at, &mut woke, out);
        // Sleep: slow and touching for long enough.
        let slow2 = r.sleep_speed * r.sleep_speed;
        for (k, b) in balls.iter_mut().enumerate() {
            if b.rest >= r.sleep_time {
                continue;
            }
            if touched[k] && b.vx * b.vx + b.vy * b.vy < slow2 {
                b.rest += hs;
                if b.rest >= r.sleep_time {
                    b.rest = r.sleep_time;
                    b.vx = 0.0;
                    b.vy = 0.0;
                }
            } else {
                b.rest = 0.0;
            }
        }
        charge(out.work - before)?;
    }
    Ok(())
}

/// If the move of `b`'s centre from `from` crosses a wall (its ends
/// included, so a joint is no gap), put the ball back at `from` and take
/// away its speed into that wall. `from` is on the right side of every
/// wall, so no centre ever reaches the wrong side.
fn hold_back(st: &Statics, b: &mut Ball, from: (f64, f64), out: &mut Outcome) -> bool {
    if (b.x, b.y) == from {
        return false;
    }
    // Every cell on the way, the two ends' first: a heap or a pin can push
    // a ball further than a cell in one piece (#699).
    let to = (b.x, b.y);
    let (last, first) = (st.grid.cell_of(to.0, to.1), st.grid.cell_of(from.0, from.1));
    let on_the_way = if last.is_some() && last == first {
        None
    } else {
        let rest = st.grid.cells_along(from, to);
        Some(
            first
                .into_iter()
                .chain(rest.filter(move |&c| Some(c) != last && Some(c) != first)),
        )
    };
    let (mx, my) = (b.x - from.0, b.y - from.1);
    for cell in last.into_iter().chain(on_the_way.into_iter().flatten()) {
        out.work += 1;
        for &item in &st.grid.cells[cell] {
            let Some(s) = (item as usize)
                .checked_sub(st.pins.len())
                .map(|k| &st.segs[k])
            else {
                continue;
            };
            out.work += 1;
            let (dx, dy) = (s.bx - s.ax, s.by - s.ay);
            let side0 = dx * (from.1 - s.ay) - dy * (from.0 - s.ax);
            let side1 = dx * (b.y - s.ay) - dy * (b.x - s.ax);
            if side0 == 0.0 || side0 * side1 > 0.0 {
                continue;
            }
            let ea = mx * (s.ay - from.1) - my * (s.ax - from.0);
            let eb = mx * (s.by - from.1) - my * (s.bx - from.0);
            if ea * eb > 0.0 {
                continue;
            }
            b.x = from.0;
            b.y = from.1;
            let len = (dx * dx + dy * dy).sqrt();
            if len > 0.0 {
                // The wall's normal towards `from`'s side.
                let (nx, ny) = if side0 > 0.0 {
                    (-dy / len, dx / len)
                } else {
                    (dy / len, -dx / len)
                };
                let vn = b.vx * nx + b.vy * ny;
                if vn < 0.0 {
                    b.vx -= nx * vn;
                    b.vy -= ny * vn;
                }
            }
            return true;
        }
    }
    false
}

/// What every contact in a piece shares.
#[derive(Clone, Copy)]
struct Feel {
    /// Below this approach speed a contact is resting: no bounce, and the
    /// ball rolls.
    rest_speed: f64,
    /// The share of a resting ball's tangential speed rolling takes away.
    roll: f64,
    /// World time at the end of the step, for events.
    time: f64,
}

/// Push `b` out of the pins and walls it overlaps, and bounce it. True if
/// it touched any.
fn statics_contacts(
    st: &Statics,
    b: &mut Ball,
    from: (f64, f64),
    feel: &Feel,
    out: &mut Outcome,
) -> bool {
    let Feel {
        rest_speed,
        roll,
        time,
    } = *feel;
    let Some(cell) = st.grid.cell_of(b.x, b.y) else {
        return false;
    };
    let r = &st.rules;
    let mut touched = false;
    for &item in &st.grid.cells[cell] {
        out.work += 1;
        let item = item as usize;
        let (nx, ny, pen, pin) = if item < st.pins.len() {
            let p = &st.pins[item];
            let dx = b.x - p.x;
            let dy = b.y - p.y;
            let d2 = dx * dx + dy * dy;
            let reach = p.r + r.radius;
            if d2 >= reach * reach {
                continue;
            }
            let d = d2.sqrt();
            let (nx, ny) = if d > 0.0 {
                (dx / d, dy / d)
            } else {
                (0.0, 1.0)
            };
            (nx, ny, reach - d, Some(item))
        } else {
            let s = &st.segs[item - st.pins.len()];
            match wall_contact(s, b.x, b.y, from, r.radius) {
                Some((nx, ny, pen)) => (nx, ny, pen, None),
                None => continue,
            }
        };
        touched = true;
        b.x += nx * pen;
        b.y += ny * pen;
        let vn = b.vx * nx + b.vy * ny;
        if vn >= 0.0 {
            continue;
        }
        let impact = -vn;
        let tx = b.vx - nx * vn;
        let ty = b.vy - ny * vn;
        let vt = (tx * tx + ty * ty).sqrt();
        let e = if impact < rest_speed || (pin.is_none() && impact < GRAZE * vt) {
            0.0
        } else {
            r.restitution
        };
        let jn = (1.0 + e) * impact;
        b.vx += nx * jn;
        b.vy += ny * jn;
        if vt > 0.0 {
            let dv = if impact < rest_speed {
                vt * roll
            } else {
                vt.min(r.friction * jn)
            };
            b.vx -= tx / vt * dv;
            b.vy -= ty / vt * dv;
        }
        if let Some(k) = pin
            && impact >= r.hit_speed
        {
            let kick = st.pins[k].kick;
            b.vx += nx * kick;
            b.vy += ny * kick;
            out.events.push(Event {
                kind: Kind::Pin,
                index: k as i64,
                ball: b.id,
                time,
            });
        }
    }
    touched
}

/// Up, against gravity; none without it.
fn up(r: &Rules) -> (f64, f64) {
    let g = (r.gravity.0 * r.gravity.0 + r.gravity.1 * r.gravity.1).sqrt();
    if g > 0.0 {
        (-r.gravity.0 / g, -r.gravity.1 / g)
    } else {
        (0.0, 0.0)
    }
}

/// Sort `order`, the balls' indices, by where the balls stand along x (ties:
/// the lower index).
fn sort_by_x(balls: &[Ball], order: &mut Vec<usize>) {
    order.clear();
    order.extend(0..balls.len());
    order.sort_by(|&a, &b| balls[a].x.total_cmp(&balls[b].x).then(a.cmp(&b)));
}

/// The part of `order` (sorted by `sort_by_x`, no ball moved since) whose
/// balls are within the waking distance of `x` along x.
fn near_x<'a>(st: &Statics, balls: &[Ball], order: &'a [usize], x: f64) -> &'a [usize] {
    let near = (2.0 + WAKE_SLOP) * st.rules.radius;
    let lo = order.partition_point(|&k| balls[k].x < x - near);
    let len = order[lo..].partition_point(|&k| balls[k].x <= x + near);
    &order[lo..lo + len]
}

/// Wake every sleeping ball that touches a place in `gone`, where a ball
/// was taken out, then those above them (`wake_above`): what it held up
/// must fall (#699). Empties `gone`.
fn wake_touching(
    st: &Statics,
    balls: &mut [Ball],
    order: &mut Vec<usize>,
    gone: &mut Vec<(f64, f64)>,
    woke: &mut Vec<usize>,
    out: &mut Outcome,
) {
    if gone.is_empty() {
        return;
    }
    let r = &st.rules;
    let near = (2.0 + WAKE_SLOP) * r.radius;
    out.work += balls.len() as u64;
    sort_by_x(balls, order);
    for &(x, y) in gone.iter() {
        for &k in near_x(st, balls, order, x) {
            out.work += 1;
            let b = &mut balls[k];
            if b.rest >= r.sleep_time && (b.x - x) * (b.x - x) + (b.y - y) * (b.y - y) < near * near
            {
                b.rest = 0.0;
                woke.push(k);
            }
        }
    }
    gone.clear();
    wake_above(st, balls, order, woke, out);
}

/// Wake every sleeping ball that an awake ball let go of in this piece (it
/// began the piece at `from` in touch, and now is out of touch, or has gone
/// from under the sleeping ball to beside it) and that nothing else holds
/// up ([`held`]), then those above them ([`wake_above`]): however slowly a
/// support slides away, what it held up falls (#699). A sleeping ball in a
/// heap that awake ones only jostle is still held, and sleeps on.
///
/// `order` is as the piece's last `ball_contacts` or `wake_above` left it:
/// sleeping balls have not moved since, so they stand in it sorted by x.
fn wake_let_go(
    st: &Statics,
    balls: &mut [Ball],
    from: &[(f64, f64)],
    order: &mut Vec<usize>,
    woke: &mut Vec<usize>,
    out: &mut Outcome,
) {
    let r = &st.rules;
    let up = up(r);
    if balls.len() < 2 || up == (0.0, 0.0) {
        return;
    }
    let asleep: Vec<usize> = order
        .iter()
        .copied()
        .filter(|&k| balls[k].rest >= r.sleep_time)
        .collect();
    if asleep.is_empty() {
        return;
    }
    let slop = WAKE_SLOP * r.radius;
    let near = 2.0 * r.radius + slop;
    let mut let_go: Vec<usize> = Vec::new();
    for (a, &was) in balls.iter().zip(from) {
        if a.rest >= r.sleep_time || (a.x, a.y) == was {
            continue;
        }
        for &q in near_x(st, balls, &asleep, was.0) {
            out.work += 1;
            let b = &balls[q];
            // Whether they touch, and how far the sleeping ball is above.
            let look = |x: f64, y: f64| {
                let (dx, dy) = (b.x - x, b.y - y);
                (dx * dx + dy * dy < near * near, dx * up.0 + dy * up.1)
            };
            let (touched, above) = look(was.0, was.1);
            let (touches, still_above) = look(a.x, a.y);
            if touched && above > -slop && (!touches || (above > slop && still_above <= slop)) {
                let_go.push(q);
            }
        }
    }
    if let_go.is_empty() {
        return;
    }
    out.work += balls.len() as u64;
    sort_by_x(balls, order);
    // Once each, however many balls let go of it.
    let_go.sort_unstable();
    let_go.dedup();
    for q in let_go {
        if balls[q].rest >= r.sleep_time && !held(st, balls, order, q, up, out) {
            balls[q].rest = 0.0;
            woke.push(q);
        }
    }
    wake_above(st, balls, order, woke, out);
}

/// Whether what ball `q` touches holds it up: something straight under it,
/// or something on each side, whose pushes add up to one straight up and
/// which are too close together for the ball to drop between them.
fn held(
    st: &Statics,
    balls: &[Ball],
    order: &[usize],
    q: usize,
    up: (f64, f64),
    out: &mut Outcome,
) -> bool {
    let r = &st.rules;
    let slop = WAKE_SLOP * r.radius;
    let b = &balls[q];
    // From each side, two of what it touches: the one with the steepest
    // push and the one that leaves the least room beside its centre line.
    let mut sides: [[Option<Prop>; 2]; 2] = [[None; 2]; 2];
    let mut under = false;
    // Something round of radius `size` (0: a wall's nearest point) whose
    // centre is (dx, dy) from the ball's, if the two touch.
    let mut push = |dx: f64, dy: f64, size: f64| {
        let rise = dx * up.0 + dy * up.1;
        let reach = size + r.radius + slop;
        if dx * dx + dy * dy >= reach * reach || rise < -slop {
            return;
        }
        let run = dx * up.1 - dy * up.0;
        if run.abs() > slop {
            let prop = Prop {
                at: (dx, dy),
                size,
                slope: rise / run.abs(),
                room: run.abs() - size,
            };
            let [steepest, nearest] = &mut sides[usize::from(run > 0.0)];
            if steepest.is_none_or(|p| prop.slope > p.slope) {
                *steepest = Some(prop);
            }
            if nearest.is_none_or(|p| prop.room < p.room) {
                *nearest = Some(prop);
            }
        } else if rise > 0.0 {
            under = true;
        }
    };
    for &k in near_x(st, balls, order, b.x) {
        out.work += 1;
        if k != q {
            push(b.x - balls[k].x, b.y - balls[k].y, r.radius);
        }
    }
    if let Some(cell) = st.grid.cell_of(b.x, b.y) {
        for &item in &st.grid.cells[cell] {
            out.work += 1;
            let item = item as usize;
            if let Some(p) = st.pins.get(item) {
                push(b.x - p.x, b.y - p.y, p.r);
            } else {
                let (x, y, _) = closest_on_seg(&st.segs[item - st.pins.len()], b.x, b.y);
                push(b.x - x, b.y - y, 0.0);
            }
        }
    }
    let [left, right] = &sides;
    under
        || left.iter().flatten().any(|a| {
            right.iter().flatten().any(|b| {
                let (dx, dy) = (a.at.0 - b.at.0, a.at.1 - b.at.1);
                let wide = a.size + b.size + 2.0 * r.radius;
                a.slope + b.slope > 0.0 && dx * dx + dy * dy < wide * wide
            })
        })
}

/// Something a ball touches on one side, for [`held`].
#[derive(Clone, Copy)]
struct Prop {
    /// From its centre (a wall's nearest point) to the ball's.
    at: (f64, f64),
    /// Its radius; 0 for a wall.
    size: f64,
    /// Its push on the ball: the rise over the run.
    slope: f64,
    /// The room it leaves beside the ball's centre line.
    room: f64,
}

/// Wake the sleeping balls resting on the balls `woke` names, those
/// resting on them, and so on up: a stack whose foot wakes wakes whole,
/// whatever the gravity and `/SleepSpeed` (#699). Empties `woke`.
fn wake_above(
    st: &Statics,
    balls: &mut [Ball],
    order: &mut Vec<usize>,
    woke: &mut Vec<usize>,
    out: &mut Outcome,
) {
    if woke.is_empty() {
        return;
    }
    let r = &st.rules;
    let near = (2.0 + WAKE_SLOP) * r.radius;
    let up = up(r);
    out.work += balls.len() as u64;
    sort_by_x(balls, order);
    let mut k = 0;
    while k < woke.len() {
        let (x, y) = (balls[woke[k]].x, balls[woke[k]].y);
        k += 1;
        for &q in near_x(st, balls, order, x) {
            out.work += 1;
            let b = &mut balls[q];
            let (dx, dy) = (b.x - x, b.y - y);
            if b.rest >= r.sleep_time
                && dx * dx + dy * dy < near * near
                && dx * up.0 + dy * up.1 > WAKE_SLOP * r.radius
            {
                b.rest = 0.0;
                woke.push(q);
            }
        }
    }
    woke.clear();
}

/// Separate and bounce overlapping balls, found by sweeping along x. A
/// sleeping ball struck hard wakes, and so does one resting on an awake
/// ball that draws away from it (#699); each that wakes goes in `woke`.
fn ball_contacts(
    st: &Statics,
    balls: &mut [Ball],
    order: &mut Vec<usize>,
    touched: &mut [bool],
    feel: &Feel,
    woke: &mut Vec<usize>,
    out: &mut Outcome,
) {
    let Feel {
        rest_speed, roll, ..
    } = *feel;
    let r = &st.rules;
    let n = balls.len();
    if n < 2 {
        return;
    }
    sort_by_x(balls, order);
    let reach = 2.0 * r.radius;
    let near = (2.0 + WAKE_SLOP) * r.radius;
    let up = up(r);
    for oi in 0..n {
        let i = order[oi];
        for &j in &order[oi + 1..] {
            out.work += 1;
            // The sweep stops at a full diameter: a ball resting on another
            // all but beside it is not looked at for waking.
            if balls[j].x - balls[i].x >= reach {
                break;
            }
            let mut wi = if balls[i].rest >= r.sleep_time {
                0.0
            } else {
                1.0
            };
            let mut wj = if balls[j].rest >= r.sleep_time {
                0.0
            } else {
                1.0
            };
            if wi + wj == 0.0 {
                continue;
            }
            let dx = balls[j].x - balls[i].x;
            let dy = balls[j].y - balls[i].y;
            let d2 = dx * dx + dy * dy;
            if d2 >= near * near {
                continue;
            }
            // A sleeping ball resting on an awake one that draws away from
            // it faster than a resting contact wakes: it was held up by
            // that ball. A ball moving past or under it, not away, leaves
            // it asleep, so a heap poured onto settles as fast as before.
            // One that leaves more slowly is `wake_let_go`'s.
            if wi * wj == 0.0 {
                // `(ox, oy)` points from the awake ball to the sleeping one.
                let (s, a, ox, oy) = if wi == 0.0 {
                    (i, j, -dx, -dy)
                } else {
                    (j, i, dx, dy)
                };
                let h = ox * up.0 + oy * up.1;
                let (vx, vy) = (balls[a].vx, balls[a].vy);
                let d = d2.sqrt().max(f64::MIN_POSITIVE);
                let away = -(vx * ox + vy * oy) / d;
                if h > WAKE_SLOP * r.radius && away > rest_speed {
                    balls[s].rest = 0.0;
                    woke.push(s);
                    if s == i {
                        wi = 1.0;
                    } else {
                        wj = 1.0;
                    }
                }
            }
            if d2 >= reach * reach {
                continue;
            }
            touched[i] = true;
            touched[j] = true;
            let d = d2.sqrt();
            let (nx, ny) = if d > 0.0 {
                (dx / d, dy / d)
            } else {
                (0.0, 1.0)
            };
            // A sleeping ball struck hard wakes before the impact is
            // shared, so it takes its part of the blow.
            let approach = (balls[i].vx - balls[j].vx) * nx + (balls[i].vy - balls[j].vy) * ny;
            if approach >= r.wake_speed {
                if wi == 0.0 {
                    balls[i].rest = 0.0;
                    woke.push(i);
                    wi = 1.0;
                }
                if wj == 0.0 {
                    balls[j].rest = 0.0;
                    woke.push(j);
                    wj = 1.0;
                }
            }
            let pen = reach - d;
            let wsum = wi + wj;
            balls[i].x -= nx * pen * wi / wsum;
            balls[i].y -= ny * pen * wi / wsum;
            balls[j].x += nx * pen * wj / wsum;
            balls[j].y += ny * pen * wj / wsum;
            let rvx = balls[j].vx - balls[i].vx;
            let rvy = balls[j].vy - balls[i].vy;
            let vn = rvx * nx + rvy * ny;
            if vn >= 0.0 {
                continue;
            }
            let impact = -vn;
            let e = if impact < rest_speed {
                0.0
            } else {
                r.restitution
            };
            let jn = (1.0 + e) * impact / wsum;
            balls[i].vx -= nx * jn * wi;
            balls[i].vy -= ny * jn * wi;
            balls[j].vx += nx * jn * wj;
            balls[j].vy += ny * jn * wj;
            let tx = rvx - nx * vn;
            let ty = rvy - ny * vn;
            let vt = (tx * tx + ty * ty).sqrt();
            if vt > 0.0 {
                let jt = if impact < rest_speed {
                    vt / wsum * roll
                } else {
                    (vt / wsum).min(r.friction * jn)
                };
                balls[i].vx += tx / vt * jt * wi;
                balls[i].vy += ty / vt * jt * wi;
                balls[j].vx -= tx / vt * jt * wj;
                balls[j].vy -= ty / vt * jt * wj;
            }
        }
    }
}

/// Take out the balls `gone` picks, keeping the rest in order, and wake
/// the rest if any went: what a removed ball held up must fall. How many
/// went.
fn remove_where(balls: &mut Vec<Ball>, gone: impl Fn(&Ball) -> bool) -> usize {
    let before = balls.len();
    balls.retain(|b| !gone(b));
    let n = before - balls.len();
    if n > 0 {
        balls.iter_mut().for_each(|b| b.rest = 0.0);
    }
    n
}

/// Read a world's balls from their records, `[x y vx vy id rest]` each.
pub fn balls_from(v: &Value) -> Result<Vec<Ball>, String> {
    let items = v
        .as_array()
        .ok_or("the world's /Balls must be an array of ball records")?;
    items
        .iter()
        .map(|b| {
            let f = b.as_array().filter(|f| f.len() == BALL_FIELDS).ok_or(
                "a ball record is [x y vx vy id rest]: add balls with worldadd, not by hand",
            )?;
            let n = |k: usize| {
                f[k].as_f64()
                    .filter(|x| x.is_finite())
                    .ok_or("a ball record holds finite numbers")
            };
            Ok(Ball {
                x: n(0)?,
                y: n(1)?,
                vx: n(2)?,
                vy: n(3)?,
                id: f[4].as_i64().ok_or("a ball's id is an integer")?,
                rest: n(5)?,
            })
        })
        .collect()
}

/// The records of `balls`, for the world's /Balls.
pub fn balls_value(balls: &[Ball]) -> Value {
    Value::Array(
        balls
            .iter()
            .map(|b| {
                Value::Array(vec![
                    Value::Real(b.x),
                    Value::Real(b.y),
                    Value::Real(b.vx),
                    Value::Real(b.vy),
                    Value::Int(b.id),
                    Value::Real(b.rest),
                ])
            })
            .collect(),
    )
}

/// The events, flat: kind index ball time, for the world's /Events.
pub fn events_value(events: &[Event]) -> Value {
    let mut v = Vec::with_capacity(events.len() * 4);
    for e in events {
        v.push(Value::Int(e.kind as i64));
        v.push(Value::Int(e.index));
        v.push(Value::Int(e.ball));
        v.push(Value::Real(e.time));
    }
    Value::Array(v)
}

// --- the operators ----------------------------------------------------------

/// Contact tests charged as one interpreter step.
const TESTS_PER_STEP: u64 = 64;
/// What a never-hit pin or pocket was last hit at: about 30 years ago.
pub const NEVER: f64 = -1e9;

fn statics_for(ctx: &Shared, id: &Value) -> Result<Rc<Statics>, PsError> {
    let found = id
        .as_i64()
        .and_then(|k| usize::try_from(k).ok())
        .and_then(|k| ctx.borrow().worlds.get(k).cloned());
    match found {
        Some(s) => Ok(s),
        None => fail(
            ctx,
            PsError::Rangecheck,
            "this is not a world: make one with worldnew, and keep the dictionary it gives",
        ),
    }
}

fn pop_number(i: &mut Interp, ctx: &Shared, what: &str) -> Result<f64, PsError> {
    match i.pop_value()?.as_f64() {
        Some(x) if x.is_finite() => Ok(x),
        _ => fail(
            ctx,
            PsError::Typecheck,
            format!("{what} must be a finite number"),
        ),
    }
}

pub(crate) fn install(interp: &mut Interp, ctx: &Shared) {
    // spec .worldnew world
    reg(interp, ctx, ".worldnew", |i, ctx| {
        let spec = i.pop_value()?;
        let st = match Statics::from_spec(&spec) {
            Ok(s) => s,
            Err(msg) => return fail(ctx, PsError::Rangecheck, msg),
        };
        let entries: usize = st.grid.cells.iter().map(Vec::len).sum();
        i.check_limits((st.pins.len() + st.segs.len() + entries) as u64 / 16 + 1)?;
        let id = {
            let mut c = ctx.borrow_mut();
            match c.worlds.iter().position(|w| w.same(&st)) {
                Some(k) => k,
                None if c.worlds.len() >= MAX_WORLDS => {
                    drop(c);
                    return fail(
                        ctx,
                        PsError::Limitcheck,
                        format!(
                            "more than {MAX_WORLDS} different worlds: make each world once, in setup, and keep it"
                        ),
                    );
                }
                None => {
                    c.worlds.push(Rc::new(st.clone()));
                    c.worlds.len() - 1
                }
            }
        };
        let empty = || Value::Array(Vec::new());
        let times = |n: usize| Value::Array(vec![Value::Real(NEVER); n]);
        let r = &st.rules;
        let world = Value::Dict(vec![
            ("Id".into(), Value::Int(id as i64)),
            ("Balls".into(), empty()),
            ("Lag".into(), Value::Real(0.0)),
            ("Time".into(), Value::Real(0.0)),
            ("Next".into(), Value::Int(0)),
            ("Events".into(), empty()),
            ("PinAt".into(), times(st.pins.len())),
            ("PocketAt".into(), times(st.pockets.len())),
            (
                "PocketCount".into(),
                Value::Array(vec![Value::Int(0); st.pockets.len()]),
            ),
            ("Radius".into(), Value::Real(r.radius)),
            ("SleepTime".into(), Value::Real(r.sleep_time)),
            ("MaxBalls".into(), Value::Int(r.max_balls as i64)),
            (
                "Pins".into(),
                spec.get("Pins").cloned().unwrap_or_else(empty),
            ),
            (
                "Walls".into(),
                spec.get("Walls").cloned().unwrap_or_else(empty),
            ),
            (
                "Pockets".into(),
                spec.get("Pockets").cloned().unwrap_or_else(empty),
            ),
        ]);
        i.push_value(&world)
    });

    // id balls lag time dt .worldstep balls lag time events
    reg(interp, ctx, ".worldstep", |i, ctx| {
        let dt = pop_number(i, ctx, "worldstep: the seconds to advance")?;
        if dt < 0.0 {
            return fail(
                ctx,
                PsError::Rangecheck,
                "worldstep: a world runs forward only (in `step`, give it `dt`)",
            );
        }
        let mut time = pop_number(i, ctx, "the world's /Time")?;
        let mut lag = pop_number(i, ctx, "the world's /Lag")?;
        let balls = i.pop_value()?;
        let st = statics_for(ctx, &i.pop_value()?)?;
        let mut balls = match balls_from(&balls) {
            Ok(b) => b,
            Err(msg) => return fail(ctx, PsError::Typecheck, msg),
        };
        let out = advance(&st, &mut balls, &mut lag, &mut time, dt, |work| {
            i.check_limits(work / TESTS_PER_STEP + 1)
        })?;
        i.push_value(&balls_value(&balls))?;
        i.push_real(lag);
        i.push_real(time);
        i.push_value(&events_value(&out.events))
    });

    // id balls ballid .worldremove balls removed
    reg(interp, ctx, ".worldremove", |i, ctx| {
        let Some(id) = i.pop_value()?.as_i64() else {
            return fail(
                ctx,
                PsError::Typecheck,
                "worldremove: a ball's id is an integer",
            );
        };
        let balls = i.pop_value()?;
        statics_for(ctx, &i.pop_value()?)?;
        let mut balls = match balls_from(&balls) {
            Ok(b) => b,
            Err(msg) => return fail(ctx, PsError::Typecheck, msg),
        };
        i.check_limits(balls.len() as u64 / TESTS_PER_STEP + 1)?;
        let n = remove_where(&mut balls, |b| b.id == id);
        i.push_value(&balls_value(&balls))?;
        i.push_bool(n > 0);
        Ok(())
    });

    // id balls pocket .worldclear balls n
    reg(interp, ctx, ".worldclear", |i, ctx| {
        let k = i.pop_value()?.as_i64();
        let balls = i.pop_value()?;
        let st = statics_for(ctx, &i.pop_value()?)?;
        let Some(p) = k
            .and_then(|k| usize::try_from(k).ok())
            .and_then(|k| st.pockets.get(k))
        else {
            return fail(
                ctx,
                PsError::Rangecheck,
                format!(
                    "worldpocketclear: no pocket {}: the world has {} (0 to n-1, in /Pockets order)",
                    k.map_or("of that kind".to_string(), |k| k.to_string()),
                    st.pockets.len()
                ),
            );
        };
        let mut balls = match balls_from(&balls) {
            Ok(b) => b,
            Err(msg) => return fail(ctx, PsError::Typecheck, msg),
        };
        i.check_limits(balls.len() as u64 / TESTS_PER_STEP + 1)?;
        let n = remove_where(&mut balls, |b| p.holds(b.x, b.y));
        i.push_value(&balls_value(&balls))?;
        i.push_int(n as i64);
        Ok(())
    });

    // id balls next x y vx vy .worldadd balls next id
    reg(interp, ctx, ".worldadd", |i, ctx| {
        let vy = pop_number(i, ctx, "worldadd: vy")?;
        let vx = pop_number(i, ctx, "worldadd: vx")?;
        let y = pop_number(i, ctx, "worldadd: y")?;
        let x = pop_number(i, ctx, "worldadd: x")?;
        let next = match i.pop_value()?.as_i64() {
            Some(n) => n,
            None => return fail(ctx, PsError::Typecheck, "the world's /Next is an integer"),
        };
        let balls = i.pop_value()?;
        let st = statics_for(ctx, &i.pop_value()?)?;
        let mut balls = match balls_from(&balls) {
            Ok(b) => b,
            Err(msg) => return fail(ctx, PsError::Typecheck, msg),
        };
        if balls.len() >= st.rules.max_balls {
            i.push_value(&balls_value(&balls))?;
            i.push_int(next);
            i.push_int(-1);
            return Ok(());
        }
        balls.push(Ball {
            x,
            y,
            vx,
            vy,
            id: next,
            rest: 0.0,
        });
        i.push_value(&balls_value(&balls))?;
        i.push_int(next + 1);
        i.push_int(next);
        Ok(())
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(entries: Vec<(&str, Value)>) -> Value {
        Value::Dict(
            entries
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        )
    }

    fn nums(v: &[f64]) -> Value {
        Value::Array(v.iter().map(|x| Value::Real(*x)).collect())
    }

    fn step(st: &Statics, balls: &mut Vec<Ball>, lag: &mut f64, t: &mut f64, dt: f64) -> Outcome {
        advance::<()>(st, balls, lag, t, dt, |_| Ok(())).unwrap()
    }

    fn ball(x: f64, y: f64, vx: f64, vy: f64, id: i64) -> Ball {
        Ball {
            x,
            y,
            vx,
            vy,
            id,
            rest: 0.0,
        }
    }

    #[test]
    fn a_ball_falls_onto_a_floor_and_sleeps() {
        let st = Statics::from_spec(&spec(vec![(
            "Walls",
            Value::Array(vec![nums(&[0.0, 0.0, 200.0, 0.0])]),
        )]))
        .unwrap();
        let mut balls = vec![ball(100.0, 50.0, 0.0, 0.0, 0)];
        let (mut lag, mut t) = (0.0, 0.0);
        for _ in 0..120 {
            step(&st, &mut balls, &mut lag, &mut t, 1.0 / 30.0);
        }
        let b = &balls[0];
        assert!((b.y - 5.0).abs() < 0.5, "resting on the floor: {b:?}");
        assert!(b.rest >= st.rules.sleep_time, "asleep: {b:?}");
        assert!((t - 4.0).abs() < 1e-9, "four seconds of world time: {t}");
    }

    /// A small generator for the poured heaps: the same on every machine.
    struct Random(u64);

    impl Random {
        /// The next number, from 0 up to 1.
        fn unit(&mut self) -> f64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    /// Hundreds of small balls poured into a box under strong gravity, with
    /// and without pins along the floor: the heap presses its bottom balls
    /// into the floor and the corners far harder than one ball's weight.
    /// Before `hold_back`, thousands of ball positions here ended below the
    /// floor or out through a corner. Several seeds: one let a ball through
    /// the floor in a version of #706 that the first seed passed.
    #[test]
    fn a_deep_heap_pressed_into_a_box_stays_inside() {
        let pour = |seed: u64, gravity: f64, radius: f64, n: usize, pins: bool| {
            let mut entries = vec![
                (
                    "Walls",
                    Value::Array(vec![nums(&[
                        0.0, 300.0, 0.0, 0.0, 100.0, 0.0, 100.0, 300.0,
                    ])]),
                ),
                ("Radius", Value::Real(radius)),
                ("Gravity", nums(&[0.0, gravity])),
            ];
            if pins {
                let row = (0..20).map(|k| nums(&[5.0 + 5.0 * k as f64, 1.0 + radius * 1.2, 1.0]));
                entries.push(("Pins", Value::Array(row.collect())));
            }
            let st = Statics::from_spec(&spec(entries)).unwrap();
            let mut balls = Vec::new();
            let (mut lag, mut t) = (0.0, 0.0);
            let mut random = Random(seed);
            for k in 0..6 * 120 {
                if k < n {
                    let u = random.unit();
                    balls.push(ball(
                        5.0 + u * 90.0,
                        290.0,
                        (u - 0.5) * 400.0,
                        0.0,
                        k as i64,
                    ));
                }
                step(&st, &mut balls, &mut lag, &mut t, 1.0 / 120.0);
                for b in &balls {
                    // Above the walls' tops a ball may fly anywhere.
                    assert!(
                        b.y >= 300.0 || (b.y > 0.0 && b.x > 0.0 && b.x < 100.0),
                        "seed {seed}, {gravity}: {b:?}"
                    );
                }
            }
        };
        std::thread::scope(|s| {
            for seeds in [[7, 8, 9], [10, 11, 12]] {
                s.spawn(move || {
                    for seed in seeds {
                        pour(seed, -3000.0, 2.0, 600, false);
                        pour(seed, -6000.0, 3.0, 400, true);
                    }
                });
            }
        });
    }

    /// A ball struck hard while asleep takes its part of the blow (Codex,
    /// PR #354: before, it woke with no speed and stayed put).
    #[test]
    fn a_sleeping_ball_struck_hard_is_knocked_away() {
        let st = Statics::from_spec(&spec(vec![(
            "Walls",
            Value::Array(vec![nums(&[0.0, 0.0, 200.0, 0.0])]),
        )]))
        .unwrap();
        let mut target = ball(50.0, 5.0, 0.0, 0.0, 0);
        target.rest = st.rules.sleep_time;
        let mut balls = vec![target, ball(30.0, 5.0, 200.0, 0.0, 1)];
        let (mut lag, mut t) = (0.0, 0.0);
        for _ in 0..6 {
            step(&st, &mut balls, &mut lag, &mut t, 1.0 / 30.0);
        }
        let target = balls.iter().find(|b| b.id == 0).unwrap();
        assert!(target.x > 60.0, "{target:?}");
    }

    /// A floor, a stack of `n` balls on it at x = 50 and a lone ball far
    /// to the left, under `rules`, settled by the solver until all are
    /// asleep.
    fn settled_stack(n: usize, rules: &[(&str, Value)]) -> (Statics, Vec<Ball>) {
        let mut entries = vec![(
            "Walls",
            Value::Array(vec![nums(&[-200.0, 0.0, 400.0, 0.0])]),
        )];
        entries.extend(rules.iter().cloned());
        let st = Statics::from_spec(&spec(entries)).unwrap();
        let mut balls: Vec<Ball> = (0..n)
            .map(|k| ball(50.0, 5.0 + 10.5 * k as f64, 0.0, 0.0, k as i64))
            .collect();
        balls.push(ball(-150.0, 5.0, 0.0, 0.0, 99));
        let (mut lag, mut t) = (0.0, 0.0);
        for _ in 0..240 {
            step(&st, &mut balls, &mut lag, &mut t, 1.0 / 60.0);
        }
        for b in &balls {
            assert!(b.rest >= st.rules.sleep_time, "settled: {b:?}");
        }
        (st, balls)
    }

    /// A ball knocked out from under a sleeping stack wakes the stack: what
    /// it held up falls (#699: before, the top balls stayed in mid-air). A
    /// sleeping ball out of reach sleeps on. Under weak gravity, or with
    /// a high `/SleepSpeed`, too.
    #[test]
    fn a_stack_struck_at_its_foot_falls() {
        let weak = [("Gravity", nums(&[0.0, -100.0]))];
        let lazy = [("SleepSpeed", Value::Real(40.0))];
        for (n, rules) in [(2, &[][..]), (3, &[][..]), (3, &weak[..]), (3, &lazy[..])] {
            let (st, mut balls) = settled_stack(n, rules);
            balls.push(ball(30.0, 5.0, 300.0, 0.0, 50));
            let (mut lag, mut t) = (0.0, 0.0);
            for _ in 0..240 {
                step(&st, &mut balls, &mut lag, &mut t, 1.0 / 60.0);
            }
            let foot = balls.iter().find(|b| b.id == 0).unwrap();
            assert!(foot.x > 70.0, "{n} {rules:?}: knocked away: {foot:?}");
            // Each ball lies on the floor or on a ball below it.
            for b in &balls {
                let held = b.y < 5.5
                    || balls
                        .iter()
                        .any(|c| c.y < b.y - 1.0 && (c.x - b.x).hypot(c.y - b.y) < 10.5);
                assert!(held, "{n} {rules:?}: in mid-air: {b:?} in {balls:?}");
            }
            // And all sleep again.
            for b in &balls {
                assert!(
                    b.rest >= st.rules.sleep_time,
                    "{n} {rules:?}: asleep: {b:?}"
                );
            }
            let far = balls.iter().find(|b| b.id == 99).unwrap();
            assert!(far.rest >= st.rules.sleep_time, "{n}: asleep: {far:?}");
            assert_eq!(far.x, -150.0, "{n}: unmoved: {far:?}");
        }
    }

    /// A sleeping ball on an awake one falls when that one is pushed away
    /// gently, slower than `/WakeSpeed`, or is taken by a pocket while
    /// still (the pocket holds its centre).
    #[test]
    fn a_sleeping_ball_falls_when_the_awake_ball_under_it_goes() {
        for pocket in [false, true] {
            let mut entries = vec![(
                "Walls",
                Value::Array(vec![nums(&[-200.0, 0.0, 400.0, 0.0])]),
            )];
            if pocket {
                entries.push(("Pockets", Value::Array(vec![nums(&[49.0, 0.0, 2.0, 10.0])])));
            }
            let st = Statics::from_spec(&spec(entries)).unwrap();
            let mut top = ball(50.0, 15.0, 0.0, 0.0, 1);
            top.rest = st.rules.sleep_time;
            let mut balls = vec![ball(50.0, 5.0, 0.0, 0.0, 0), top];
            if !pocket {
                balls.push(ball(30.0, 5.0, 60.0, 0.0, 2));
            }
            let (mut lag, mut t) = (0.0, 0.0);
            for _ in 0..120 {
                step(&st, &mut balls, &mut lag, &mut t, 1.0 / 60.0);
            }
            assert_eq!(balls.iter().any(|b| b.id == 0), !pocket);
            let top = balls.iter().find(|b| b.id == 1);
            // Over the pocket, the top ball falls into it too.
            assert!(
                top.is_none_or(|b| b.y < 12.0),
                "pocket {pocket}: fell: {top:?}"
            );
        }
    }

    /// However slowly the ball under a sleeping one slides away, the top
    /// ball falls once the two are out of touch, a tenth of a radius apart
    /// (#699: before, pushed at 11 to 30 units a second, it left the top
    /// ball at (50, 15)). Pushed slower, the ball under it stops while they
    /// still touch, and the top ball rests on it. And all sleep again.
    #[test]
    fn a_sleeping_ball_falls_however_slowly_the_ball_under_it_leaves() {
        let weak = [("Gravity", nums(&[0.0, -100.0]))];
        let lazy = [("SleepSpeed", Value::Real(40.0))];
        for rules in [&[][..], &weak[..], &lazy[..]] {
            let mut entries = vec![(
                "Walls",
                Value::Array(vec![nums(&[-200.0, 0.0, 400.0, 0.0])]),
            )];
            entries.extend(rules.iter().cloned());
            let st = Statics::from_spec(&spec(entries)).unwrap();
            for speed in [3, 6, 9, 11, 12, 13, 15, 18, 20, 24, 27, 30, 35, 40, 60, 80] {
                for dir in [-1.0, 1.0] {
                    // Alone, or in the pocket between it and a sleeping one.
                    for pocket in [false, true] {
                        let vx = dir * f64::from(speed);
                        let mut balls = vec![ball(50.0, 5.0, vx, 0.0, 0)];
                        let mut top = ball(50.0, 15.0, 0.0, 0.0, 1);
                        if pocket {
                            let mut other = ball(50.0 - dir * 11.0, 5.0, 0.0, 0.0, 2);
                            other.rest = st.rules.sleep_time;
                            balls.push(other);
                            top.x = 50.0 - dir * 5.5;
                            top.y = 5.0 + (100.0_f64 - 5.5 * 5.5).sqrt();
                        }
                        top.rest = st.rules.sleep_time;
                        balls.push(top);
                        let (mut lag, mut t) = (0.0, 0.0);
                        for _ in 0..480 {
                            step(&st, &mut balls, &mut lag, &mut t, 1.0 / 60.0);
                        }
                        let what = format!("{rules:?} {vx} pocket {pocket}: {balls:?}");
                        let top = balls.iter().find(|b| b.id == 1).unwrap();
                        let touches = |id| {
                            let b = balls.iter().find(|b| b.id == id);
                            b.is_some_and(|b| (top.x - b.x).hypot(top.y - b.y) < 10.5)
                        };
                        // On the floor, on the ball that stopped under it,
                        // or sunk between the two.
                        assert!(
                            top.y < 5.5 || (touches(0) && (speed < 11 || touches(2))),
                            "in mid-air: {what}"
                        );
                        for b in &balls {
                            assert!(b.rest >= st.rules.sleep_time, "asleep: {what}");
                        }
                    }
                }
            }
        }
    }

    /// A ball that leaves a sleeping one others still hold does not wake it:
    /// one on the floor, one in the pocket between two sleeping balls, one
    /// between a ball and a wall. Gone from under it to beside it, without
    /// leaving, it no longer holds one that has nothing else.
    #[test]
    fn a_sleeping_ball_still_held_sleeps_on() {
        let st = Statics::from_spec(&spec(vec![
            (
                "Walls",
                Value::Array(vec![nums(&[0.0, 100.0, 0.0, 0.0, 400.0, 0.0])]),
            ),
            (
                "Pins",
                Value::Array(vec![
                    nums(&[194.0, 40.0, 2.0]),
                    nums(&[206.0, 40.0, 2.0]),
                    nums(&[292.7, 39.9, 2.0]),
                    nums(&[307.3, 39.9, 2.0]),
                ]),
            ),
        ]))
        .unwrap();
        let high = 5.0 + 75.0_f64.sqrt();
        // The sleeping ball, what else sleeps, where an awake ball goes
        // from and to, and whether the sleeping one wakes.
        type Case<'a> = ((f64, f64), &'a [(f64, f64)], [(f64, f64); 2], bool);
        let cases: [Case; 12] = [
            ((60.0, 5.0), &[], [(50.0, 5.0), (49.0, 5.0)], false),
            (
                (55.0, high),
                &[(50.0, 5.0), (60.0, 5.0)],
                [(45.2, high - 1.0), (44.0, high - 1.0)],
                false,
            ),
            // Held by the ball on one side and the wall on the other.
            (
                (5.0, 13.0),
                &[(11.0, 5.0)],
                [(14.9, 14.0), (16.0, 14.0)],
                false,
            ),
            // Beside a ball it leans on, with one under its other side.
            (
                (55.0, high),
                &[(50.0, 5.0), (65.0, high)],
                [(60.0, 5.0), (61.0, 5.0)],
                false,
            ),
            // On two pins; and level with two it can drop between.
            ((200.0, 43.6), &[], [(200.0, 33.7), (200.0, 32.0)], false),
            ((300.0, 40.0), &[], [(303.0, 30.0), (303.4, 30.0)], true),
            // Between two whose pushes add up to one down.
            (
                (50.0, 35.0),
                &[(40.1, 35.4), (59.9, 34.7)],
                [(53.0, 25.0), (53.4, 25.0)],
                true,
            ),
            // The ball that wedged it from beside, level with it, goes.
            (
                (55.0, high),
                &[(50.0, 5.0)],
                [(64.9, high), (66.0, high)],
                true,
            ),
            // Only one side left, or nothing.
            (
                (55.0, high),
                &[(50.0, 5.0)],
                [(60.0, 5.0), (61.0, 5.0)],
                true,
            ),
            ((50.0, 15.0), &[], [(53.0, 5.0), (53.4, 5.0)], true),
            // From under it to beside it, in touch all the way.
            ((50.0, 15.0), &[], [(59.9, 14.0), (60.0, 15.0)], true),
            // Moved, but still under it.
            ((50.0, 15.0), &[], [(51.0, 5.0), (52.0, 5.0)], false),
        ];
        for (at, others, [from, to], wakes) in cases {
            let mut balls: Vec<Ball> = [at]
                .iter()
                .chain(others)
                .map(|&(x, y)| Ball {
                    rest: st.rules.sleep_time,
                    ..ball(x, y, 0.0, 0.0, 0)
                })
                .collect();
            let mut was: Vec<(f64, f64)> = balls.iter().map(|b| (b.x, b.y)).collect();
            balls.push(ball(to.0, to.1, 0.0, 0.0, 1));
            was.push(from);
            let mut order = Vec::new();
            sort_by_x(&balls, &mut order);
            wake_let_go(
                &st,
                &mut balls,
                &was,
                &mut order,
                &mut Vec::new(),
                &mut Outcome::default(),
            );
            assert_eq!(balls[0].rest == 0.0, wakes, "{at:?} {others:?} {to:?}");
            for b in &balls[1..=others.len()] {
                assert!(b.rest > 0.0, "{at:?}: only what it held: {b:?}");
            }
        }
    }

    /// Two pins do not hold a ball 10 across when the opening between them
    /// is wider, level or one above the other, however slowly the ball under
    /// it leaves (from the review of PR #741).
    #[test]
    fn a_ball_drops_between_pins_too_far_apart_to_hold_it() {
        for pins in [
            [[42.7, 14.9, 2.0], [57.3, 14.9, 2.0]],
            [[43.9, 10.8, 2.0], [57.4, 15.2, 2.0]],
        ] {
            let st = Statics::from_spec(&spec(vec![
                ("Walls", Value::Array(vec![nums(&[0.0, 0.0, 200.0, 0.0])])),
                ("Pins", Value::Array(pins.iter().map(|p| nums(p)).collect())),
            ]))
            .unwrap();
            for vx in [12.0, 15.0, 20.0, 25.0, 30.0, 40.0, 60.0] {
                let mut top = ball(50.0, 15.0, 0.0, 0.0, 1);
                top.rest = st.rules.sleep_time;
                let mut balls = vec![ball(50.0, 5.0, vx, 0.0, 0), top];
                let (mut lag, mut t) = (0.0, 0.0);
                for _ in 0..240 {
                    step(&st, &mut balls, &mut lag, &mut t, 1.0 / 60.0);
                }
                let foot = (balls[1].x - balls[0].x).hypot(balls[1].y - balls[0].y);
                assert!(balls[1].y < 5.5 || foot < 10.5, "{vx} {pins:?}: {balls:?}");
            }
        }
    }

    /// Worlds whose numbers overflow, and moves of no finite length, are
    /// no panic (from the review of PR #741).
    #[test]
    fn a_world_too_large_for_its_numbers_does_not_panic() {
        let floor = || Value::Array(vec![nums(&[0.0, 0.0, 100.0, 0.0])]);
        for entries in [
            vec![("Radius", Value::Real(1e308)), ("Walls", floor())],
            vec![
                ("Walls", floor()),
                ("Pins", Value::Array(vec![nums(&[0.0, -1.7e308, 1e308])])),
            ],
            vec![(
                "Walls",
                Value::Array(vec![nums(&[0.0, 1.7e308, 0.0, -1.7e308])]),
            )],
        ] {
            let st = Statics::from_spec(&spec(entries)).unwrap();
            let mut balls = vec![
                ball(50.0, 50.0, 10.0, 0.0, 0),
                ball(52.0, 60.0, 0.0, 0.0, 1),
            ];
            let (mut lag, mut t) = (0.0, 0.0);
            for _ in 0..60 {
                step(&st, &mut balls, &mut lag, &mut t, 1.0 / 30.0);
            }
            for to in [f64::NAN, f64::INFINITY, 1.7e308] {
                let mut b = ball(to, -to, 0.0, 0.0, 0);
                hold_back(&st, &mut b, (0.0, 50.0), &mut Outcome::default());
            }
        }
    }

    /// Many balls leaving many sleeping ones at once ask once for each
    /// sleeping one whether it is held: asking again for each ball that
    /// left took over a hundred times the tests (from the review of PR
    /// #741).
    #[test]
    fn a_crowd_leaving_a_crowd_costs_no_more_than_its_contacts() {
        let st = Statics::from_spec(&spec(vec![(
            "Walls",
            Value::Array(vec![nums(&[0.0, 0.0, 200.0, 0.0])]),
        )]))
        .unwrap();
        let n = 400;
        let mut balls: Vec<Ball> = (0..2 * n)
            .map(|k| Ball {
                rest: if k < n { st.rules.sleep_time } else { 0.0 },
                ..ball(if k < n { 50.0 } else { 61.0 }, 5.0, 0.0, 0.0, k as i64)
            })
            .collect();
        let was: Vec<_> = balls
            .iter()
            .map(|b| (if b.x > 60.0 { 60.0 } else { b.x }, b.y))
            .collect();
        let mut order = Vec::new();
        sort_by_x(&balls, &mut order);
        let mut out = Outcome::default();
        wake_let_go(&st, &mut balls, &was, &mut order, &mut Vec::new(), &mut out);
        assert!(balls[..n].iter().all(|b| b.rest > 0.0), "on the floor");
        assert!(out.work < 1_000_000, "{} tests", out.work);
    }

    /// A ball taken from the foot of a heap of 4096 wakes the heap above it,
    /// for the cost of looking near each ball that woke: scanning them all
    /// for each took over nine million tests (#699).
    #[test]
    fn waking_a_deep_heap_looks_only_near_each_ball() {
        let high = 3.0_f64.sqrt() * 2.0;
        let st = Statics::from_spec(&spec(vec![
            (
                "Walls",
                Value::Array(vec![nums(&[
                    0.0, 900.0, 0.0, 0.0, 258.0, 0.0, 258.0, 900.0,
                ])]),
            ),
            ("Radius", Value::Real(2.0)),
            ("Pockets", Value::Array(vec![nums(&[129.5, 0.0, 1.0, 4.0])])),
        ]))
        .unwrap();
        let mut balls: Vec<Ball> = (0..64 * 64)
            .map(|k| {
                let (row, col) = (k / 64, k % 64);
                let x = 2.0 + 4.0 * col as f64 + if row % 2 == 1 { 2.0 } else { 0.0 };
                Ball {
                    rest: if k == 32 { 0.0 } else { st.rules.sleep_time },
                    ..ball(x, 2.0 + high * row as f64, 0.0, 0.0, k as i64)
                }
            })
            .collect();
        let (mut lag, mut t) = (0.0, 0.0);
        let out = step(&st, &mut balls, &mut lag, &mut t, st.rules.step);
        assert_eq!(balls.len(), 4095, "the pocket took one");
        let awake = balls.iter().filter(|b| b.rest < st.rules.sleep_time);
        assert!(awake.count() > 2000, "the heap above it woke");
        assert!(out.work < 1_000_000, "{} tests", out.work);
    }

    /// Heaps poured from many seeds settle and sleep: a ball that leaves
    /// another does not wake a heap over and over (#699). A crowded heap
    /// may keep a few balls jostling, as it did before that rule (42 and 14
    /// awake, 11 and 13 heaps whole). The bounds are just above what this
    /// one gives, 47 and 14, 11 and 13: a step that changes the numbers may
    /// move them, one that keeps heaps awake must not.
    #[test]
    fn poured_heaps_fall_asleep() {
        let world = |entries| Statics::from_spec(&spec(entries)).unwrap();
        // pkpachinko's tray, and a plain pkphysics box.
        let tray = world(vec![
            (
                "Walls",
                Value::Array(vec![
                    nums(&[18.0, 76.0, 18.0, 16.0, 178.0, 16.0, 178.0, 76.0]),
                    nums(&[186.0, 98.0, 176.0, 82.0]),
                ]),
            ),
            ("Radius", Value::Real(3.5)),
            ("Restitution", Value::Real(0.3)),
            ("Friction", Value::Real(0.0)),
        ]);
        let plain = world(vec![(
            "Walls",
            Value::Array(vec![nums(&[
                0.0, 400.0, 0.0, 0.0, 150.0, 0.0, 150.0, 400.0,
            ])]),
        )]);
        for (name, st, count, most, least) in
            [("tray", &tray, 100, 60, 10), ("box", &plain, 60, 20, 12)]
        {
            let (mut awake, mut whole) = (0, 0);
            for seed in 0..16 {
                let mut random = Random(seed * 7919 + 7);
                let mut balls = Vec::new();
                let (mut lag, mut t) = (0.0, 0.0);
                for k in 0..2 * count + 360 {
                    if k % 2 == 0 && k < 2 * count {
                        let (u, v) = (random.unit(), random.unit());
                        balls.push(if name == "tray" {
                            ball(168.0 + 4.0 * u, 80.0, -20.0 - 380.0 * v, -20.0, k)
                        } else {
                            ball(10.0 + 130.0 * u, 380.0, 200.0 * (v - 0.5), 0.0, k)
                        });
                    }
                    step(st, &mut balls, &mut lag, &mut t, 1.0 / 60.0);
                }
                let up = balls.iter().filter(|b| b.rest < st.rules.sleep_time);
                let up = up.count();
                awake += up;
                whole += usize::from(up == 0);
            }
            let poured = 16 * count as usize;
            println!("{name}: {awake} of {poured} awake after 6 s; {whole} of 16 asleep whole");
            assert!(awake <= most, "{name}: {awake} of {poured} awake");
            assert!(whole >= least, "{name}: {whole} of 16 heaps asleep whole");
        }
    }

    /// A sleeping ball on an awake one that starts to drop from rest falls
    /// with it, though under weak gravity and a high `/SleepSpeed` the one
    /// under it is still slow when they part.
    #[test]
    fn a_sleeping_ball_falls_with_a_ball_dropping_from_under_it() {
        let st = Statics::from_spec(&spec(vec![
            (
                "Walls",
                Value::Array(vec![nums(&[-200.0, -100.0, 400.0, -100.0])]),
            ),
            ("Gravity", nums(&[0.0, -100.0])),
            ("SleepSpeed", Value::Real(40.0)),
        ]))
        .unwrap();
        let mut top = ball(50.0, 15.0, 0.0, 0.0, 1);
        top.rest = st.rules.sleep_time;
        let mut balls = vec![ball(50.0, 5.0, 0.0, 0.0, 0), top];
        let (mut lag, mut t) = (0.0, 0.0);
        for _ in 0..60 {
            step(&st, &mut balls, &mut lag, &mut t, 1.0 / 60.0);
        }
        assert!(balls[1].y < 5.0, "fell: {:?}", balls[1]);
    }

    #[test]
    fn a_move_crosses_a_pocket_whatever_its_direction() {
        let p = Pocket {
            x: 0.0,
            y: 49.0,
            w: 100.0,
            h: 1.0,
            pass: false,
        };
        assert!(
            p.crossed((50.0, 51.0), (50.0, 47.0)),
            "straight down, over it"
        );
        assert!(p.crossed((-10.0, 49.5), (110.0, 49.5)), "straight across");
        assert!(p.crossed((50.0, 49.5), (50.0, 49.5)), "no move, inside");
        assert!(
            p.crossed((50.0, 50.0), (50.0, 50.0)),
            "no move, on the edge"
        );
        assert!(!p.crossed((50.0, 51.0), (50.0, 51.0)), "no move, outside");
        assert!(!p.crossed((-10.0, 51.0), (110.0, 51.0)), "across, above");
        assert!(!p.crossed((101.0, 60.0), (101.0, 40.0)), "down, beside");
        assert!(
            p.crossed((-5.0, 55.0), (5.0, 45.0)),
            "a diagonal over the corner"
        );
        assert!(
            !p.crossed((-5.0, 45.0), (-1.0, 49.0)),
            "a diagonal short of it"
        );
    }

    /// However far a ball is moved in one piece, no wall on its way is
    /// passed: the cells between the move's two ends are looked at, and a
    /// move that starts or ends off the grid too (#699: before, only the
    /// cells of the two ends were).
    #[test]
    fn a_ball_moved_far_in_one_piece_is_held_at_the_wall() {
        // Two floors, one a box's: the grid's cells are 40 across.
        let st = Statics::from_spec(&spec(vec![(
            "Walls",
            Value::Array(vec![
                nums(&[0.0, 0.0, 400.0, 0.0]),
                nums(&[0.0, -300.0, 400.0, -300.0]),
                nums(&[600.0, 400.0, 600.0, -400.0]),
            ]),
        )]))
        .unwrap();
        for (from, to) in [
            ((200.0, 100.0), (200.0, -100.0)),
            ((200.0, 60.0), (290.0, -70.0)),
            ((290.0, 60.0), (200.0, -70.0)),
            ((200.0, -150.0), (110.0, 70.0)),
            ((200.0, 5.0), (200.0, -60.0)),
            // From above the grid to below it, and to one side of it.
            ((200.0, 500.0), (200.0, -500.0)),
            ((500.0, 5.0), (900.0, 5.0)),
            ((200.0, 900.0), (500.0, -900.0)),
        ] {
            let mut b = ball(to.0, to.1, to.0 - from.0, to.1 - from.1, 0);
            assert!(
                hold_back(&st, &mut b, from, &mut Outcome::default()),
                "{from:?} to {to:?}: passed a wall: {b:?}"
            );
            assert_eq!((b.x, b.y), from);
        }
        // A long move that meets no wall is left alone.
        for (from, to) in [
            ((200.0, 20.0), (200.0, 900.0)),
            ((20.0, -20.0), (580.0, -290.0)),
            ((450.0, 100.0), (450.0, -350.0)),
        ] {
            let mut b = ball(to.0, to.1, 0.0, 0.0, 0);
            assert!(!hold_back(&st, &mut b, from, &mut Outcome::default()));
            assert_eq!((b.x, b.y), to);
        }
    }

    #[test]
    fn a_fast_ball_does_not_pass_through_a_wall() {
        let st = Statics::from_spec(&spec(vec![
            (
                "Walls",
                Value::Array(vec![nums(&[100.0, -100.0, 100.0, 100.0])]),
            ),
            ("Gravity", nums(&[0.0, 0.0])),
        ]))
        .unwrap();
        let mut balls = vec![ball(0.0, 0.0, 20000.0, 0.0, 0)];
        let (mut lag, mut t) = (0.0, 0.0);
        for _ in 0..30 {
            step(&st, &mut balls, &mut lag, &mut t, 1.0 / 30.0);
            assert!(balls[0].x < 100.0, "{:?}", balls[0]);
        }
    }

    #[test]
    fn a_pin_hit_is_an_event_and_a_pocket_takes_the_ball() {
        let st = Statics::from_spec(&spec(vec![
            ("Pins", Value::Array(vec![nums(&[100.0, 100.0, 4.0])])),
            (
                "Pockets",
                Value::Array(vec![nums(&[0.0, 0.0, 300.0, 20.0])]),
            ),
        ]))
        .unwrap();
        let mut balls = vec![ball(101.0, 200.0, 0.0, 0.0, 7)];
        let (mut lag, mut t) = (0.0, 0.0);
        let mut events = Vec::new();
        for _ in 0..60 {
            events.extend(step(&st, &mut balls, &mut lag, &mut t, 1.0 / 30.0).events);
        }
        assert!(balls.is_empty());
        assert_eq!(events[0].kind, Kind::Pin);
        assert_eq!((events[0].index, events[0].ball), (0, 7));
        let last = events.last().unwrap();
        assert_eq!((last.kind, last.index, last.ball), (Kind::Pocket, 0, 7));
    }

    #[test]
    fn ticks_of_whole_steps_run_exactly_those_steps() {
        let st = Statics::from_spec(&spec(vec![])).unwrap();
        let (mut lag, mut t) = (0.0, 0.0);
        let mut balls = Vec::new();
        for _ in 0..1000 {
            step(&st, &mut balls, &mut lag, &mut t, 1.0 / 60.0);
        }
        assert_eq!((t * 240.0).round(), 4000.0);
        assert!(lag < 1e-9);
    }
    #[test]
    fn a_ball_runs_up_a_rail_and_round_an_arc_without_hopping() {
        // A launch lane up the right side and a half circle over the top
        // made of 48 segments, as `worldarc` would give it.
        let mut arc = Vec::new();
        for k in 0..=48 {
            let a = std::f64::consts::PI * k as f64 / 48.0;
            arc.push(150.0 + 140.0 * a.cos());
            arc.push(300.0 + 140.0 * a.sin());
        }
        let st = Statics::from_spec(&spec(vec![(
            "Walls",
            Value::Array(vec![
                nums(&[290.0, 0.0, 290.0, 300.0]),
                nums(&[275.0, 0.0, 275.0, 290.0]),
                nums(&arc),
            ]),
        )]))
        .unwrap();
        let mut balls = vec![ball(282.5, 20.0, 0.0, 1100.0, 0)];
        let (mut lag, mut t) = (0.0, 0.0);
        let mut on_arc = 0;
        for _ in 0..240 {
            step(&st, &mut balls, &mut lag, &mut t, 1.0 / 240.0);
            let b = &balls[0];
            if b.y > 350.0 {
                on_arc += 1;
                let d = ((b.x - 150.0) * (b.x - 150.0) + (b.y - 300.0) * (b.y - 300.0)).sqrt();
                assert!(
                    d > 140.0 - 5.0 - 1.0 && d < 140.0 - 5.0 + 0.5,
                    "off the arc at {b:?}: {d}"
                );
            }
            if b.x < 20.0 {
                break;
            }
        }
        assert!(on_arc > 20, "it went round: {on_arc} steps on the arc");
        assert!(
            balls[0].x < 150.0,
            "and came down the far side: {:?}",
            balls[0]
        );
    }
}
