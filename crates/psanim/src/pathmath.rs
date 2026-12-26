//! Arc-length geometry on paths: flattening, measuring, sampling, trimming.
//!
//! Everything here is pure data in, data out, on [`pscat::host::PathSegment`]
//! lists in user space. The operators in [`crate::ops`] read the current path
//! from the interpreter, call into this module, and write the result back.

use std::convert::Infallible;

use pscat::host::PathSegment;

/// One subpath as a polyline: its points, and whether `closepath` ended it
/// (the closing edge back to the first point is then part of its length).
#[derive(Clone, Debug, PartialEq)]
pub struct Poly {
    pub points: Vec<(f64, f64)>,
    pub closed: bool,
}

impl Poly {
    /// The edges, including the closing one.
    fn edges(&self) -> impl Iterator<Item = ((f64, f64), (f64, f64))> + '_ {
        let n = self.points.len();
        let count = if self.closed && n > 1 {
            n
        } else {
            n.saturating_sub(1)
        };
        (0..count).map(move |i| (self.points[i], self.points[(i + 1) % n]))
    }

    pub fn length(&self) -> f64 {
        self.edges().map(|(a, b)| dist(a, b)).sum()
    }
}

fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    (b.0 - a.0).hypot(b.1 - a.1)
}

fn lerp(a: (f64, f64), b: (f64, f64), u: f64) -> (f64, f64) {
    (a.0 + (b.0 - a.0) * u, a.1 + (b.1 - a.1) * u)
}

/// Counts items of work and hands them to a host's check in batches, so a
/// long loop can stop on an interpreter's limits: `check(items)` every
/// [`Meter::BATCH`] items and for what is left at the end.
pub(crate) struct Meter<F> {
    items: u64,
    check: F,
}

impl<E, F: FnMut(u64) -> Result<(), E>> Meter<F> {
    pub(crate) const BATCH: u64 = 4096;

    pub(crate) fn new(check: F) -> Self {
        Meter { items: 0, check }
    }

    fn add(&mut self, items: u64) -> Result<(), E> {
        self.items += items;
        if self.items >= Self::BATCH {
            self.finish()?;
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<(), E> {
        (self.check)(std::mem::take(&mut self.items))
    }
}

/// A [`Meter`] for a caller with no limits.
fn unlimited() -> Meter<impl FnMut(u64) -> Result<(), Infallible>> {
    Meter::new(|_| Ok(()))
}

/// Flatten a path into polylines. `tolerance` is the chord length, in user
/// units, a curve is cut into (each curve gets between 4 and 200 chords).
pub fn flatten(path: &[PathSegment], tolerance: f64) -> Vec<Poly> {
    let Ok(polys) = flatten_metered(path, tolerance, &mut unlimited());
    polys
}

/// [`flatten`], an item of work for every segment and every chord of a
/// curve, counted before the chords are made.
pub(crate) fn flatten_metered<E, F: FnMut(u64) -> Result<(), E>>(
    path: &[PathSegment],
    tolerance: f64,
    meter: &mut Meter<F>,
) -> Result<Vec<Poly>, E> {
    let tol = if tolerance.is_finite() && tolerance > 0.0 {
        tolerance
    } else {
        1.0
    };
    let mut out: Vec<Poly> = Vec::new();
    let mut cur: Option<Poly> = None;
    let mut start = (0.0, 0.0);
    for seg in path {
        meter.add(1)?;
        match *seg {
            PathSegment::MoveTo(x, y) => {
                out.extend(cur.take().filter(|p| p.points.len() > 1));
                start = (x, y);
                cur = Some(Poly {
                    points: vec![(x, y)],
                    closed: false,
                });
            }
            PathSegment::LineTo(x, y) => {
                if let Some(p) = cur.as_mut() {
                    p.points.push((x, y));
                }
            }
            PathSegment::CurveTo(x1, y1, x2, y2, x3, y3) => {
                if let Some(p) = cur.as_mut() {
                    let p0 = *p.points.last().unwrap_or(&start);
                    let ctrl =
                        dist(p0, (x1, y1)) + dist((x1, y1), (x2, y2)) + dist((x2, y2), (x3, y3));
                    let n = ((ctrl / tol).ceil() as usize).clamp(4, 200);
                    meter.add(n as u64)?;
                    for i in 1..=n {
                        let t = i as f64 / n as f64;
                        let mt = 1.0 - t;
                        let (a, b, c, d) =
                            (mt * mt * mt, 3.0 * mt * mt * t, 3.0 * mt * t * t, t * t * t);
                        p.points.push((
                            a * p0.0 + b * x1 + c * x2 + d * x3,
                            a * p0.1 + b * y1 + c * y2 + d * y3,
                        ));
                    }
                }
            }
            PathSegment::Close => {
                if let Some(mut p) = cur.take() {
                    // A closing edge of zero length adds nothing.
                    if p.points.len() > 1 && dist(*p.points.last().unwrap(), p.points[0]) < 1e-9 {
                        p.points.pop();
                    }
                    p.closed = true;
                    if p.points.len() > 1 {
                        out.push(p);
                    }
                    // PostScript leaves the current point at the subpath's
                    // start after closepath; a lineto continues from there.
                    cur = Some(Poly {
                        points: vec![start],
                        closed: false,
                    });
                }
            }
        }
    }
    out.extend(cur.filter(|p| p.points.len() > 1));
    meter.finish()?;
    Ok(out)
}

pub fn total_length(polys: &[Poly]) -> f64 {
    polys.iter().map(Poly::length).sum()
}

/// The point at arc length `s` along the polylines taken one after another,
/// and the direction of travel there in degrees (PostScript's convention:
/// counterclockwise from +x). `s` is clamped to the path. `None` for an
/// empty path.
pub fn point_at(polys: &[Poly], s: f64) -> Option<(f64, f64, f64)> {
    let total = total_length(polys);
    let mut left = if s.is_nan() { 0.0 } else { s.clamp(0.0, total) };
    let mut last: Option<((f64, f64), (f64, f64))> = None;
    for poly in polys {
        for (a, b) in poly.edges() {
            let len = dist(a, b);
            if len <= 0.0 {
                continue;
            }
            last = Some((a, b));
            if left <= len {
                let p = lerp(a, b, left / len);
                return Some((p.0, p.1, (b.1 - a.1).atan2(b.0 - a.0).to_degrees()));
            }
            left -= len;
        }
    }
    // Rounding left a sliver past the last edge: its end point.
    last.map(|(a, b)| (b.0, b.1, (b.1 - a.1).atan2(b.0 - a.0).to_degrees()))
        .or_else(|| {
            polys
                .first()
                .and_then(|p| p.points.first())
                .map(|p| (p.0, p.1, 0.0))
        })
}

/// The part of one polyline between arc lengths `s0` and `s1`.
fn trim_poly(poly: &Poly, s0: f64, s1: f64, out: &mut Vec<PathSegment>) {
    let len = poly.length();
    if s1 <= s0 || len <= 0.0 {
        return;
    }
    if s0 <= 0.0 && s1 >= len {
        let mut pts = poly.points.iter();
        if let Some(p) = pts.next() {
            out.push(PathSegment::MoveTo(p.0, p.1));
        }
        out.extend(pts.map(|p| PathSegment::LineTo(p.0, p.1)));
        if poly.closed {
            out.push(PathSegment::Close);
        }
        return;
    }
    let mut pos = 0.0;
    let mut started = false;
    for (a, b) in poly.edges() {
        let l = dist(a, b);
        let (e0, e1) = (pos, pos + l);
        pos = e1;
        if l <= 0.0 || e1 <= s0 {
            continue;
        }
        if e0 >= s1 {
            break;
        }
        if !started {
            let p = lerp(a, b, ((s0 - e0) / l).clamp(0.0, 1.0));
            out.push(PathSegment::MoveTo(p.0, p.1));
            started = true;
        }
        let p = lerp(a, b, ((s1 - e0) / l).clamp(0.0, 1.0));
        out.push(PathSegment::LineTo(p.0, p.1));
    }
}

/// The part of the path between fractions `u0` and `u1` of its total
/// length, the subpaths taken one after another: at `u1 = 0.5` the first
/// half of the ink is there, whichever subpaths that covers.
pub fn trim(polys: &[Poly], u0: f64, u1: f64) -> Vec<PathSegment> {
    let total = total_length(polys);
    let (s0, s1) = (u0.clamp(0.0, 1.0) * total, u1.clamp(0.0, 1.0) * total);
    let mut out = Vec::new();
    let mut pos = 0.0;
    for poly in polys {
        let len = poly.length();
        trim_poly(
            poly,
            s0 - pos,
            (s1 - pos).min(len + if u1 >= 1.0 { 1.0 } else { 0.0 }),
            &mut out,
        );
        pos += len;
    }
    out
}

/// Each subpath trimmed to the same fractions of its own length, so all of
/// them grow together.
pub fn trim_each(polys: &[Poly], u0: f64, u1: f64) -> Vec<PathSegment> {
    let mut out = Vec::new();
    for poly in polys {
        let len = poly.length();
        let end = if u1 >= 1.0 {
            len + 1.0
        } else {
            u1.clamp(0.0, 1.0) * len
        };
        trim_poly(poly, u0.clamp(0.0, 1.0) * len, end, &mut out);
    }
    out
}

/// `n` points evenly spaced by arc length along the whole path, as a flat
/// `[x0, y0, x1, y1, ...]`. An open path's samples include both ends; a
/// path whose subpaths are all closed is sampled as a loop (no repeated end
/// point).
pub fn resample(polys: &[Poly], n: usize) -> Vec<f64> {
    let Ok(out) = resample_metered(polys, n, &mut unlimited());
    out
}

/// [`resample`], an item of work for every edge passed and every point
/// (#674). The samples come in order along the path, so one walk over the
/// edges serves them all: each is what [`point_at`] gives at its arc length,
/// but for the rounding of the lengths before it (`point_at` takes them off
/// one by one; here they are summed as [`total_length`] sums them). A sample
/// that falls on the end of a subpath is that end, not the next one's start.
pub(crate) fn resample_metered<E, F: FnMut(u64) -> Result<(), E>>(
    polys: &[Poly],
    n: usize,
    meter: &mut Meter<F>,
) -> Result<Vec<f64>, E> {
    let total = total_length(polys);
    let looped = !polys.is_empty() && polys.iter().all(|p| p.closed);
    let mut out = Vec::with_capacity(n * 2);
    // The most the sums of lengths can be off by rounding: a sample this
    // close past a subpath's end is on it (the next one may start far away),
    // but for the path's own end.
    let terms = polys.iter().map(|p| p.points.len() + 1).sum::<usize>() + 2;
    let slack = total * f64::EPSILON * terms as f64;
    struct Edge {
        a: (f64, f64),
        b: (f64, f64),
        len: f64,
        /// The arc length its subpath starts at, and its own two ends within
        /// the subpath.
        base: f64,
        from: f64,
        to: f64,
    }
    let mut start = 0.0;
    let mut edges = polys.iter().flat_map(|poly| {
        let (base, mut from) = (start, 0.0);
        start += poly.length();
        poly.edges().map(move |(a, b)| {
            let len = dist(a, b);
            let e = Edge {
                a,
                b,
                len,
                base,
                from,
                to: from + len,
            };
            from = e.to;
            e
        })
    });
    let mut edge: Option<Edge> = None;
    // The end of the last edge with a length.
    let mut last = None;
    for i in 0..n {
        meter.add(1)?;
        let u = if looped {
            i as f64 / n as f64
        } else if n > 1 {
            i as f64 / (n - 1) as f64
        } else {
            0.0
        };
        let s = u * total;
        let s = if s.is_nan() { 0.0 } else { s.clamp(0.0, total) };
        // On to the first edge that reaches s: at a corner, the edge that
        // ends there. Edges of no length are passed over.
        let point = loop {
            if let Some(e) = &edge {
                let along = s - e.base;
                if e.len > 0.0 && along <= e.to {
                    let u = ((along - e.from) / e.len).clamp(0.0, 1.0);
                    break Some(lerp(e.a, e.b, u));
                }
            }
            meter.add(1)?;
            edge = edges.next();
            let Some(e) = &edge else {
                // Rounding left a sliver past the last edge: its end. A path
                // of no length: its first point.
                break last.or_else(|| polys.first()?.points.first().copied());
            };
            let before = last;
            if e.len > 0.0 {
                last = Some(e.b);
            }
            if e.from == 0.0 && before.is_some() && s < total && s - e.base <= slack {
                break before;
            }
        };
        out.extend(point.into_iter().flat_map(|(x, y)| [x, y]));
    }
    meter.finish()?;
    Ok(out)
}

/// Twice the signed area of the polygon `[x0, y0, x1, y1, ...]`: positive
/// when it runs counter-clockwise (y up).
pub(crate) fn signed_area2(p: &[f64]) -> f64 {
    let n = p.len() / 2;
    (0..n)
        .map(|k| {
            let j = (k + 1) % n;
            p[2 * k] * p[2 * j + 1] - p[2 * j] * p[2 * k + 1]
        })
        .sum()
}

/// The points `b` (`[x0, y0, x1, y1, ...]`, a closed outline) started from
/// the place that lies closest to the points of `a`, by the sum of squared
/// distances between pairs. Morphing `a` into the result moves every point
/// the least, so the shape melts rather than twists. If the two outlines run
/// in opposite senses, `b` is also walked backward so that they agree (a
/// morph between opposite senses collapses to nothing on the way). `a` and
/// `b` must have the same length.
pub fn align_outline(a: &[f64], b: &[f64]) -> Vec<f64> {
    let n = a.len() / 2;
    if n == 0 || a.len() != b.len() {
        return b.to_vec();
    }
    let reversed = signed_area2(a) * signed_area2(b) < 0.0;
    let at = |shift: usize, k: usize| {
        if reversed {
            (shift + n - k) % n
        } else {
            (shift + k) % n
        }
    };
    let cost = |shift: usize| -> f64 {
        (0..n)
            .map(|k| {
                let j = at(shift, k);
                let (dx, dy) = (a[2 * k] - b[2 * j], a[2 * k + 1] - b[2 * j + 1]);
                dx * dx + dy * dy
            })
            .sum()
    };
    let shift = (0..n)
        .map(|s| (cost(s), s))
        .fold(
            (f64::INFINITY, 0),
            |best, c| if c.0 < best.0 { c } else { best },
        )
        .1;
    let mut out = Vec::with_capacity(b.len());
    for k in 0..n {
        let j = at(shift, k);
        out.extend([b[2 * j], b[2 * j + 1]]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use PathSegment::*;

    #[test]
    fn align_finds_the_start_and_direction() {
        let a = [0.0, 0.0, 10.0, 0.0, 10.0, 10.0, 0.0, 10.0];
        // The same square started at (10, 10) and walked the other way round.
        let b = [10.0, 10.0, 10.0, 0.0, 0.0, 0.0, 0.0, 10.0];
        assert_eq!(align_outline(&a, &b), a);
        assert_eq!(align_outline(&a, &a), a);
        // Started elsewhere but walked the same way: only the start moves.
        let c = [10.0, 10.0, 0.0, 10.0, 0.0, 0.0, 10.0, 0.0];
        assert_eq!(align_outline(&a, &c), a);
    }

    fn square() -> Vec<PathSegment> {
        vec![
            MoveTo(0.0, 0.0),
            LineTo(10.0, 0.0),
            LineTo(10.0, 10.0),
            LineTo(0.0, 10.0),
            Close,
        ]
    }

    #[test]
    fn closed_square_measures_its_closing_edge() {
        let polys = flatten(&square(), 1.0);
        assert_eq!(polys.len(), 1);
        assert!(polys[0].closed);
        assert_eq!(total_length(&polys), 40.0);
    }

    #[test]
    fn circle_length_is_close_to_2_pi_r() {
        // Four Bezier quadrants of a radius-100 circle.
        let k = 55.228_474_983;
        let path = vec![
            MoveTo(100.0, 0.0),
            CurveTo(100.0, k, k, 100.0, 0.0, 100.0),
            CurveTo(-k, 100.0, -100.0, k, -100.0, 0.0),
            CurveTo(-100.0, -k, -k, -100.0, 0.0, -100.0),
            CurveTo(k, -100.0, 100.0, -k, 100.0, 0.0),
            Close,
        ];
        let len = total_length(&flatten(&path, 1.0));
        assert!((len - 200.0 * std::f64::consts::PI).abs() < 0.5, "{len}");
    }

    #[test]
    fn point_at_walks_edges_and_reports_heading() {
        let polys = flatten(&square(), 1.0);
        assert_eq!(point_at(&polys, 5.0), Some((5.0, 0.0, 0.0)));
        assert_eq!(point_at(&polys, 15.0), Some((10.0, 5.0, 90.0)));
        let (x, y, a) = point_at(&polys, 35.0).unwrap();
        assert_eq!((x, y, a), (0.0, 5.0, -90.0));
        // Clamped at both ends.
        assert_eq!(point_at(&polys, -4.0).unwrap().0, 0.0);
        let end = point_at(&polys, 1e9).unwrap();
        assert!(end.0.abs() < 1e-9 && end.1.abs() < 1e-9);
        assert_eq!(point_at(&[], 1.0), None);
    }

    #[test]
    fn trim_takes_the_middle() {
        let polys = flatten(&square(), 1.0);
        let t = trim(&polys, 0.125, 0.375);
        assert_eq!(
            t,
            vec![MoveTo(5.0, 0.0), LineTo(10.0, 0.0), LineTo(10.0, 5.0)]
        );
        assert!(trim(&polys, 0.5, 0.5).is_empty());
        assert!(trim(&polys, 0.7, 0.2).is_empty());
    }

    #[test]
    fn full_trim_keeps_the_path_closed() {
        let polys = flatten(&square(), 1.0);
        let t = trim(&polys, 0.0, 1.0);
        assert_eq!(t.last(), Some(&Close));
        assert_eq!(t.len(), 5);
    }

    #[test]
    fn trim_runs_through_subpaths_in_order() {
        let two = vec![
            MoveTo(0.0, 0.0),
            LineTo(10.0, 0.0),
            MoveTo(0.0, 5.0),
            LineTo(10.0, 5.0),
        ];
        let polys = flatten(&two, 1.0);
        assert_eq!(polys.len(), 2);
        // 75% of the ink: all of the first line, half of the second.
        let t = trim(&polys, 0.0, 0.75);
        assert_eq!(
            t,
            vec![
                MoveTo(0.0, 0.0),
                LineTo(10.0, 0.0),
                MoveTo(0.0, 5.0),
                LineTo(5.0, 5.0)
            ]
        );
        // trim_each grows both together.
        let t = trim_each(&polys, 0.0, 0.5);
        assert_eq!(
            t,
            vec![
                MoveTo(0.0, 0.0),
                LineTo(5.0, 0.0),
                MoveTo(0.0, 5.0),
                LineTo(5.0, 5.0)
            ]
        );
    }

    #[test]
    fn trimmed_length_is_proportional() {
        let polys = flatten(&square(), 1.0);
        for (u0, u1) in [(0.0, 0.3), (0.2, 0.9), (0.45, 0.55), (0.0, 1.0)] {
            let t = trim(&polys, u0, u1);
            let len = total_length(&flatten(&t, 1.0));
            assert!((len - (u1 - u0) * 40.0).abs() < 1e-9, "{u0} {u1} {len}");
        }
    }

    #[test]
    fn resample_open_and_closed() {
        let line = flatten(&[MoveTo(0.0, 0.0), LineTo(10.0, 0.0)], 1.0);
        assert_eq!(resample(&line, 3), vec![0.0, 0.0, 5.0, 0.0, 10.0, 0.0]);
        let sq = flatten(&square(), 1.0);
        assert_eq!(
            resample(&sq, 4),
            vec![0.0, 0.0, 10.0, 0.0, 10.0, 10.0, 0.0, 10.0]
        );
        assert!(resample(&[], 4).is_empty());
    }

    /// `resample` as it was before #674: a walk from the start for every
    /// sample. The reference for the one walk.
    fn resample_by_walks(polys: &[Poly], n: usize) -> Vec<f64> {
        let total = total_length(polys);
        let looped = polys.iter().all(|p| p.closed);
        let last = if looped { n } else { n - 1 } as f64;
        (0..n)
            .filter_map(|i| point_at(polys, i as f64 / last * total))
            .flat_map(|(x, y, _)| [x, y])
            .collect()
    }

    /// How many numbers differ in any bit, and by how much at most.
    fn differ(a: &[f64], b: &[f64]) -> (usize, f64) {
        assert_eq!(a.len(), b.len());
        a.iter().zip(b).fold((0, 0.0), |(k, d), (x, y)| {
            (
                k + usize::from(x.to_bits() != y.to_bits()),
                (x - y).abs().max(d),
            )
        })
    }

    #[test]
    fn one_walk_gives_the_points_a_walk_for_each_gave() {
        // Whole lengths: the same to the bit, on corners and on the ends of
        // subpaths too, open and closed, with an edge of no length.
        let whole = |closed: bool| {
            let mut p = Vec::new();
            for k in 0..3 {
                let x = 50.0 * f64::from(k);
                p.extend([
                    MoveTo(x, 0.0),
                    LineTo(x + 8.0, 6.0),
                    LineTo(x + 8.0, 6.0),
                    LineTo(x + 8.0, 16.0),
                    LineTo(x + 20.0, 16.0),
                ]);
                p.extend(closed.then_some(Close));
            }
            flatten(&p, 1.0)
        };
        for closed in [false, true] {
            let polys = whole(closed);
            for n in [2, 3, 4, 7, 49, 97, 193] {
                let (a, b) = (resample(&polys, n), resample_by_walks(&polys, n));
                assert_eq!(differ(&a, &b).0, 0, "closed {closed}, {n} points");
            }
        }
        // Lengths that round: within a hair, on no other subpath.
        let k = 55.228_474_983;
        let round = |x: f64| {
            [
                MoveTo(x + 100.0, 0.0),
                CurveTo(x + 100.0, k, x + k, 100.0, x, 100.0),
                LineTo(x - 33.3, 7.7),
                Close,
            ]
        };
        let polys = flatten(&[round(0.0), round(400.0), round(800.0)].concat(), 1.0);
        for n in [2, 3, 6, 9, 192, 1000, 20_000] {
            let (_, d) = differ(&resample(&polys, n), &resample_by_walks(&polys, n));
            assert!(d < 1e-9, "{n} points: {d:e}");
        }
        // Equal subpaths (coordinates that move exactly, lengths that
        // round), a sample on the end of each: that end, where a walk for
        // each gave the next one's start for some.
        for copies in 2..=9 {
            for edges in 1..=7 {
                let polys: Vec<Poly> = (0..copies)
                    .map(|k| Poly {
                        points: (0..=edges)
                            .map(|e| {
                                let e = f64::from(e);
                                let y = (3789.0 * (e * 1.3).sin()).round() / 1024.0;
                                (1000.0 * f64::from(k) + 1.125 * e, y)
                            })
                            .collect(),
                        closed: false,
                    })
                    .collect();
                let out = resample(&polys, copies as usize + 1);
                for (k, poly) in polys.iter().enumerate() {
                    let end = poly.points[edges as usize];
                    let got = (out[2 * k + 2], out[2 * k + 3]);
                    let off = (got.0 - end.0).hypot(got.1 - end.1);
                    assert!(
                        off < 1e-9,
                        "{copies} of {edges} edges, the end of {k}: {got:?}"
                    );
                }
            }
        }
        // A last subpath shorter than the rounding of a long path before it
        // still ends the path.
        let back_and_forth = Poly {
            points: (0..=10_000)
                .map(|k| (100.0 * f64::from(k % 2), 0.0))
                .collect(),
            closed: false,
        };
        let speck = Poly {
            points: vec![(0.0, 100.0), (1e-6, 100.0)],
            closed: false,
        };
        let out = resample(&[back_and_forth, speck], 2);
        assert_eq!(out[..3], [0.0, 0.0, 1e-6]);
        assert_eq!(out[3], 100.0);
        // A polyline with no points does not hide the ones after it.
        let empty = Poly {
            points: Vec::new(),
            closed: false,
        };
        let line = Poly {
            points: vec![(0.0, 0.0), (10.0, 0.0)],
            closed: false,
        };
        assert_eq!(resample(&[empty.clone(), line], 2), [0.0, 0.0, 10.0, 0.0]);
        assert!(resample(&[empty], 2).is_empty());
        // Paths with no length at all.
        let dot = vec![Poly {
            points: vec![(3.0, 4.0), (3.0, 4.0)],
            closed: false,
        }];
        assert_eq!(resample(&dot, 2), [3.0, 4.0, 3.0, 4.0]);
        assert_eq!(resample(&dot, 2), resample_by_walks(&dot, 2));
    }

    #[test]
    fn work_grows_with_the_path_plus_the_points_and_stops_when_told() {
        // A walk from the start for every point would be 2e9 edges.
        let (edges, n) = (100_000, 20_000);
        let zigzag = vec![Poly {
            points: (0..=edges)
                .map(|i| (f64::from(i), f64::from(i % 2)))
                .collect(),
            closed: false,
        }];
        let mut items = 0;
        let mut meter = Meter::new(|k| {
            items += k;
            Ok::<(), ()>(())
        });
        let out = resample_metered(&zigzag, n, &mut meter).unwrap();
        assert_eq!(out.len(), 2 * n);
        let most = edges as u64 + n as u64 + 1;
        assert!((n as u64..=most).contains(&items), "{items} items");
        // Curves are counted before their chords are made: a check that
        // fails is asked no more, a batch or so after its limit.
        let mut path = vec![MoveTo(0.0, 0.0)];
        path.resize(1001, CurveTo(0.0, 900.0, 900.0, -900.0, 0.0, 0.0));
        let mut items = 0;
        let mut meter = Meter::new(|k| {
            items += k;
            if items > 10_000 { Err(()) } else { Ok(()) }
        });
        assert_eq!(flatten_metered(&path, 1.0, &mut meter), Err(()));
        assert!(items < 10_000 + 2 * Meter::<fn(u64) -> Result<(), ()>>::BATCH);
    }

    #[test]
    fn lineto_after_close_starts_from_the_subpath_start() {
        let path = vec![
            MoveTo(0.0, 0.0),
            LineTo(4.0, 0.0),
            LineTo(4.0, 3.0),
            Close,
            LineTo(0.0, -5.0),
        ];
        let polys = flatten(&path, 1.0);
        assert_eq!(polys.len(), 2);
        assert_eq!(polys[1].points, vec![(0.0, 0.0), (0.0, -5.0)]);
        assert_eq!(total_length(&polys), 12.0 + 5.0);
    }
}
