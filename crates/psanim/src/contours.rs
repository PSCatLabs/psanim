//! Morphing shapes of several contours (#17): a glyph with holes, a word,
//! a cluster of blobs.
//!
//! A shape here is a list of contours, each a closed outline as a flat
//! `[x0, y0, x1, y1, ...]` (what [`resample_each`] gives). [`align_contours`]
//! decides, once, which contour of one shape becomes which of the other and
//! turns each pair to its best start and sense; [`morph_contours`] draws the
//! shape `u` of the way between, every frame, in time linear in the points.
//!
//! The pairing is by role first: a contour that winds the way the shape's
//! largest one does is an outline, one that winds the other way is a hole,
//! and holes only pair with holes, so at both ends a shape fills as itself
//! (nonzero or even-odd), and no hole is turned into an outline on the way.
//! Containment is not kept: a hole that shrinks about its own centre while
//! its outline travels far can come out of it for a while. Within a role the
//! pairs are the assignment of least total cost, the cost of a pair being
//! how far its centres lie apart plus how much its sizes differ. A contour
//! left without a partner shrinks to its own centre, or grows from it.

use pscat::host::PathSegment;

use crate::pathmath::{self, Meter, Poly};

/// Every subpath resampled on its own to `n` points (a closed one as a
/// loop, as [`pathmath::resample`] does it), its work counted by `meter`.
pub fn resample_each<E, F: FnMut(u64) -> Result<(), E>>(
    polys: &[Poly],
    n: usize,
    meter: &mut Meter<F>,
) -> Result<Vec<Vec<f64>>, E> {
    polys
        .iter()
        .map(|p| pathmath::resample_metered(std::slice::from_ref(p), n, meter))
        .collect()
}

/// What matching needs to know of one contour.
struct Stat {
    /// The mean of its points (evenly spaced, so the centre of its outline).
    cx: f64,
    cy: f64,
    /// Twice its signed area: positive counter-clockwise (y up).
    area2: f64,
}

fn stat(p: &[f64]) -> Stat {
    let n = (p.len() / 2).max(1) as f64;
    let (sx, sy) = p
        .chunks(2)
        .fold((0.0, 0.0), |(x, y), q| (x + q[0], y + q[1]));
    Stat {
        cx: sx / n,
        cy: sy / n,
        area2: pathmath::signed_area2(p),
    }
}

/// The winding of the shape's largest contour (the first of equals), or 0
/// for a shape with no area at all.
fn dominant_sign(stats: &[Stat]) -> f64 {
    let mut best: Option<&Stat> = None;
    for s in stats {
        if best.is_none_or(|b| s.area2.abs() > b.area2.abs()) {
            best = Some(s);
        }
    }
    best.map_or(0.0, |s| s.area2.signum() * f64::from(s.area2 != 0.0))
}

/// The diagonal of the box around every point of both shapes: the unit the
/// matching cost is measured in, so it does not depend on scale.
fn span(a: &[Vec<f64>], b: &[Vec<f64>]) -> f64 {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for q in a.iter().chain(b).flat_map(|c| c.chunks(2)) {
        x0 = x0.min(q[0]);
        y0 = y0.min(q[1]);
        x1 = x1.max(q[0]);
        y1 = y1.max(q[1]);
    }
    let d = (x1 - x0).hypot(y1 - y0);
    if d.is_finite() && d > 0.0 { d } else { 1.0 }
}

/// The least-cost assignment of rows to distinct columns (rows <= columns),
/// as the column of each row: the Hungarian method with potentials, O(n²m).
/// Ties go to the lower index, so the answer is the same on every platform.
fn assign(cost: &[Vec<f64>]) -> Vec<usize> {
    let n = cost.len();
    let m = cost.first().map_or(0, Vec::len);
    debug_assert!(n <= m);
    let mut u = vec![0.0; n + 1];
    let mut v = vec![0.0; m + 1];
    let mut p = vec![0usize; m + 1];
    let mut way = vec![0usize; m + 1];
    for i in 1..=n {
        p[0] = i;
        let mut j0 = 0;
        let mut minv = vec![f64::INFINITY; m + 1];
        let mut used = vec![false; m + 1];
        loop {
            used[j0] = true;
            let i0 = p[j0];
            let (mut delta, mut j1) = (f64::INFINITY, 0);
            for j in 1..=m {
                if !used[j] {
                    let cur = cost[i0 - 1][j - 1] - u[i0] - v[j];
                    if cur < minv[j] {
                        minv[j] = cur;
                        way[j] = j0;
                    }
                    if minv[j] < delta {
                        delta = minv[j];
                        j1 = j;
                    }
                }
            }
            if j1 == 0 {
                break; // unreachable with finite costs; never loop forever
            }
            for j in 0..=m {
                if used[j] {
                    u[p[j]] += delta;
                    v[j] -= delta;
                } else {
                    minv[j] -= delta;
                }
            }
            j0 = j1;
            if p[j0] == 0 {
                break;
            }
        }
        while j0 != 0 {
            let j1 = way[j0];
            p[j0] = p[j1];
            j0 = j1;
        }
    }
    let mut out = vec![0; n];
    for j in 1..=m {
        if p[j] != 0 {
            out[p[j] - 1] = j - 1;
        }
    }
    out
}

/// The pairs `(index in a, index in b)` of least total cost, as many as the
/// smaller list holds.
fn pairs(cost: &dyn Fn(usize, usize) -> f64, na: usize, nb: usize) -> Vec<(usize, usize)> {
    if na == 0 || nb == 0 {
        return Vec::new();
    }
    // Costs are bounded so that the potentials stay finite.
    let c = |i, j| {
        let x: f64 = cost(i, j);
        if x.is_finite() { x.min(1e12) } else { 1e12 }
    };
    if na <= nb {
        let m: Vec<Vec<f64>> = (0..na)
            .map(|i| (0..nb).map(|j| c(i, j)).collect())
            .collect();
        assign(&m).into_iter().enumerate().collect()
    } else {
        let m: Vec<Vec<f64>> = (0..nb)
            .map(|j| (0..na).map(|i| c(i, j)).collect())
            .collect();
        let mut out: Vec<(usize, usize)> = assign(&m)
            .into_iter()
            .enumerate()
            .map(|(j, i)| (i, j))
            .collect();
        out.sort_unstable();
        out
    }
}

/// `b` laid out against `a` for [`morph_contours`]: entry `k` is the contour
/// of `b` that `a[k]` becomes, started and walked to move least
/// ([`pathmath::align_outline`]), or empty where `a[k]` has no partner and
/// shrinks away; after `a.len()` entries come `b`'s contours that had none,
/// which grow. Every non-empty contour must hold the same number of points as
/// its partner (the caller checks it).
pub fn align_contours(a: &[Vec<f64>], b: &[Vec<f64>]) -> Vec<Vec<f64>> {
    let (sa, sb): (Vec<Stat>, Vec<Stat>) = (
        a.iter().map(|c| stat(c)).collect(),
        b.iter().map(|c| stat(c)).collect(),
    );
    let (da, db) = (dominant_sign(&sa), dominant_sign(&sb));
    // A hole winds against the shape's largest contour; a contour with no
    // area counts as an outline.
    let hole = |s: &Stat, d: f64| s.area2 * d < 0.0;
    let unit = span(a, b);
    let mut out: Vec<Vec<f64>> = vec![Vec::new(); a.len()];
    let mut taken = vec![false; b.len()];
    for want_hole in [false, true] {
        let ia: Vec<usize> = (0..a.len())
            .filter(|&k| !a[k].is_empty() && hole(&sa[k], da) == want_hole)
            .collect();
        let ib: Vec<usize> = (0..b.len())
            .filter(|&k| !b[k].is_empty() && hole(&sb[k], db) == want_hole)
            .collect();
        let cost = |i: usize, j: usize| {
            let (p, q) = (&sa[ia[i]], &sb[ib[j]]);
            let size = (p.area2.abs() / 2.0).sqrt() - (q.area2.abs() / 2.0).sqrt();
            ((p.cx - q.cx).powi(2) + (p.cy - q.cy).powi(2) + size * size) / (unit * unit)
        };
        for (i, j) in pairs(&cost, ia.len(), ib.len()) {
            out[ia[i]] = pathmath::align_outline(&a[ia[i]], &b[ib[j]]);
            taken[ib[j]] = true;
        }
    }
    // The shapes wind opposite ways (two fonts, say): the pairs were turned
    // to agree with `a`, so the contours that grow are turned too, or a hole
    // growing inside an outline would fill instead of cut.
    let flip = da * db < 0.0;
    for (k, c) in b.iter().enumerate() {
        if !taken[k] && !c.is_empty() {
            out.push(if flip { reversed(c) } else { c.clone() });
        }
    }
    out
}

/// The same outline walked the other way round from the same first point.
fn reversed(c: &[f64]) -> Vec<f64> {
    let n = c.len() / 2;
    (0..n)
        .flat_map(|k| {
            let j = (n - k) % n;
            [c[2 * j], c[2 * j + 1]]
        })
        .collect()
}

/// The shape `u` of the way from `a` to `b`, contour `k` of one to contour
/// `k` of the other, each a closed subpath. A contour with no partner (the
/// other list is shorter, or its entry is empty) shrinks to its centre as `u`
/// goes to 1, or grows from it; one shrunk or grown to nothing is left out,
/// so a stroke draws no dot for it. `Err(k)`: contours `k` of the two hold
/// different numbers of points.
pub fn morph_contours(a: &[Vec<f64>], b: &[Vec<f64>], u: f64) -> Result<Vec<PathSegment>, usize> {
    let mut path = Vec::new();
    let mut emit = |pts: &mut dyn Iterator<Item = (f64, f64)>| {
        for (k, (x, y)) in pts.enumerate() {
            path.push(if k == 0 {
                PathSegment::MoveTo(x, y)
            } else {
                PathSegment::LineTo(x, y)
            });
        }
        path.push(PathSegment::Close);
    };
    let scaled = |c: &[f64], s: f64| {
        let st = stat(c);
        c.chunks(2)
            .map(|q| (st.cx + (q[0] - st.cx) * s, st.cy + (q[1] - st.cy) * s))
            .collect::<Vec<_>>()
    };
    for k in 0..a.len().max(b.len()) {
        let p = a.get(k).filter(|c| !c.is_empty());
        let q = b.get(k).filter(|c| !c.is_empty());
        match (p, q) {
            (Some(p), Some(q)) => {
                if p.len() != q.len() {
                    return Err(k);
                }
                emit(
                    &mut p
                        .chunks(2)
                        .zip(q.chunks(2))
                        .map(|(p, q)| (p[0] + (q[0] - p[0]) * u, p[1] + (q[1] - p[1]) * u)),
                );
            }
            (Some(p), None) if u < 1.0 => emit(&mut scaled(p, 1.0 - u).into_iter()),
            (None, Some(q)) if u > 0.0 => emit(&mut scaled(q, u).into_iter()),
            _ => {}
        }
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square of side `s` with its lower left corner at (x, y), counter-
    /// clockwise, or clockwise (a hole) when `hole`.
    fn sq(x: f64, y: f64, s: f64, hole: bool) -> Vec<f64> {
        let mut c = vec![x, y, x + s, y, x + s, y + s, x, y + s];
        if hole {
            c = reversed(&c);
        }
        c
    }

    #[test]
    fn pairs_by_position_and_keeps_holes_with_holes() {
        // A: a big outline with a hole on the left; B: the same outline with
        // a hole on the right and another on the left, listed in another
        // order.
        let a = vec![sq(0.0, 0.0, 100.0, false), sq(10.0, 40.0, 20.0, true)];
        let b = vec![
            sq(70.0, 40.0, 20.0, true),
            sq(0.0, 0.0, 100.0, false),
            sq(12.0, 40.0, 20.0, true),
        ];
        let out = align_contours(&a, &b);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0], sq(0.0, 0.0, 100.0, false));
        // The left hole is the one at x = 12, turned to start where a's does.
        assert_eq!(out[1], reversed(&sq(12.0, 40.0, 20.0, false)));
        assert_eq!(out[2], sq(70.0, 40.0, 20.0, true));
    }

    #[test]
    fn a_hole_does_not_pair_with_an_outline_even_when_closer() {
        let a = vec![sq(0.0, 0.0, 100.0, false), sq(40.0, 40.0, 20.0, false)];
        let b = vec![sq(0.0, 0.0, 100.0, false), sq(40.0, 40.0, 20.0, true)];
        let out = align_contours(&a, &b);
        // a's small outline has no outline to go to: it shrinks, and b's
        // hole grows.
        assert_eq!(out.len(), 3);
        assert!(out[1].is_empty());
        assert_eq!(out[2], b[1]);
    }

    #[test]
    fn opposite_fonts_turn_the_growing_contours_too() {
        // b winds the other way round everywhere: its outline is clockwise.
        let a = vec![sq(0.0, 0.0, 100.0, false)];
        let b = vec![sq(0.0, 0.0, 100.0, true), sq(40.0, 40.0, 20.0, false)];
        let out = align_contours(&a, &b);
        assert_eq!(out[0], sq(0.0, 0.0, 100.0, false));
        // The hole of b grows as a hole of a's sense: clockwise.
        assert!(pathmath::signed_area2(&out[1]) < 0.0);
    }

    #[test]
    fn morph_grows_and_shrinks_about_the_centre() {
        let a = vec![sq(0.0, 0.0, 10.0, false)];
        let b = vec![Vec::new(), sq(100.0, 0.0, 10.0, false)];
        let half = morph_contours(&a, &b, 0.5).unwrap();
        let polys = pathmath::flatten(&half, 1.0);
        assert_eq!(polys.len(), 2);
        assert_eq!(polys[0].points[0], (2.5, 2.5));
        assert_eq!(polys[1].points[0], (102.5, 2.5));
        // At the ends the contour that is not there is left out.
        assert_eq!(
            pathmath::flatten(&morph_contours(&a, &b, 0.0).unwrap(), 1.0).len(),
            1
        );
        let end = morph_contours(&a, &b, 1.0).unwrap();
        assert_eq!(pathmath::flatten(&end, 1.0)[0].points[0], (100.0, 0.0));
        assert_eq!(
            morph_contours(&a, &[sq(0.0, 0.0, 1.0, false)[..6].to_vec()], 0.5),
            Err(0)
        );
    }

    #[test]
    fn assignment_is_optimal_and_rectangular() {
        let c = [[4.0, 1.0, 3.0], [2.0, 0.0, 5.0]];
        let m: Vec<Vec<f64>> = c.iter().map(|r| r.to_vec()).collect();
        assert_eq!(assign(&m), vec![1, 0]);
        let cost = |i: usize, j: usize| c[j][i];
        // Three rows into two columns: the one left over is row 2.
        assert_eq!(pairs(&cost, 3, 2), vec![(0, 1), (1, 0)]);
    }

    #[test]
    fn resample_each_keeps_subpaths_apart() {
        use PathSegment::*;
        let path = [
            MoveTo(0.0, 0.0),
            LineTo(10.0, 0.0),
            LineTo(10.0, 10.0),
            LineTo(0.0, 10.0),
            Close,
            MoveTo(20.0, 0.0),
            LineTo(30.0, 0.0),
            LineTo(30.0, 10.0),
            LineTo(20.0, 10.0),
            Close,
        ];
        let mut meter = Meter::new(|_| Ok::<(), ()>(()));
        let each = resample_each(&pathmath::flatten(&path, 1.0), 4, &mut meter).unwrap();
        assert_eq!(
            each,
            vec![sq(0.0, 0.0, 10.0, false), sq(20.0, 0.0, 10.0, false)]
        );
    }
}
