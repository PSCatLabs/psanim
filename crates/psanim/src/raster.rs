//! Pixel operations on premultiplied RGBA8 buffers: the compositing a layer
//! needs, a Gaussian-like blur, temporal accumulation for motion blur, and
//! the conversions an encoder or a thumbnail wants.
//!
//! Buffers are `width * height * 4` bytes, rows top to bottom, each colour
//! channel already multiplied by alpha: the layout of
//! [`pscat::Page::premultiplied_rgba8`]. Nothing here depends on the
//! interpreter, a platform, or a clock.

/// How a layer's pixels combine with what is under them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blend {
    /// Source over destination.
    Normal,
    /// Add, clamped: light on light. Glows and sparks.
    Add,
    /// `1 - (1 - a)(1 - b)`: a gentler lightening than `Add`.
    Screen,
    /// `a * b`: darkening, like ink on paper.
    Multiply,
}

impl Blend {
    pub const NAMES: &'static [&'static str] = &["normal", "add", "screen", "multiply"];

    pub fn from_name(name: &str) -> Option<Blend> {
        Some(match name {
            "normal" => Blend::Normal,
            "add" => Blend::Add,
            "screen" => Blend::Screen,
            "multiply" => Blend::Multiply,
            _ => return None,
        })
    }
}

#[inline]
fn mul255(a: u32, b: u32) -> u32 {
    // Exact a*b/255 rounded, for a, b in 0..=255.
    let t = a * b + 128;
    (t + (t >> 8)) >> 8
}

/// Composite `src` onto `dst` with a uniform `opacity` (0..=1).
pub fn composite(dst: &mut [u8], src: &[u8], opacity: f64, blend: Blend) {
    debug_assert_eq!(dst.len(), src.len());
    let op = (opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
    if op == 0 {
        return;
    }
    for (d, s) in dst
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(src.as_chunks::<4>().0)
    {
        if s[3] == 0 && (blend != Blend::Add || (s[0] | s[1] | s[2]) == 0) {
            continue;
        }
        let sa = mul255(u32::from(s[3]), op);
        let sc = [
            mul255(u32::from(s[0]), op),
            mul255(u32::from(s[1]), op),
            mul255(u32::from(s[2]), op),
        ];
        let da = u32::from(d[3]);
        match blend {
            Blend::Normal => {
                let inv = 255 - sa;
                for c in 0..3 {
                    d[c] = (sc[c] + mul255(u32::from(d[c]), inv)).min(255) as u8;
                }
                d[3] = (sa + mul255(da, inv)).min(255) as u8;
            }
            Blend::Add => {
                for c in 0..3 {
                    d[c] = (sc[c] + u32::from(d[c])).min(255) as u8;
                }
                d[3] = (sa + da).min(255) as u8;
                // Keep the pixel premultiplied: no channel above alpha.
                let a = d[3];
                for c in &mut d[..3] {
                    *c = (*c).min(a);
                }
            }
            Blend::Screen => {
                for c in 0..3 {
                    let dc = u32::from(d[c]);
                    d[c] = (sc[c] + dc - mul255(sc[c], dc)).min(255) as u8;
                }
                d[3] = (sa + da - mul255(sa, da)).min(255) as u8;
            }
            Blend::Multiply => {
                // Premultiplied multiply: s*d + s*(1-da) + d*(1-sa).
                for c in 0..3 {
                    let dc = u32::from(d[c]);
                    d[c] = (mul255(sc[c], dc) + mul255(sc[c], 255 - da) + mul255(dc, 255 - sa))
                        .min(255) as u8;
                }
                d[3] = (sa + da - mul255(sa, da)).min(255) as u8;
            }
        }
    }
}

/// [`composite`] over the rectangle `area` (x0, y0, x1, y1, exclusive
/// ends) of two canvases `w` pixels wide. Where every pixel of `src`
/// outside `area` is transparent black this gives the bytes a whole-canvas
/// [`composite`] gives, without visiting the rest.
pub fn composite_area(
    dst: &mut [u8],
    src: &[u8],
    w: usize,
    area: [usize; 4],
    opacity: f64,
    blend: Blend,
) {
    let [x0, y0, x1, y1] = area;
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    for y in y0..y1 {
        let span = (y * w + x0) * 4..(y * w + x1) * 4;
        composite(&mut dst[span.clone()], &src[span], opacity, blend);
    }
}

/// One box-blur pass along rows (`horizontal`) or columns.
fn box_pass(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize, horizontal: bool) {
    let (lines, len) = if horizontal { (h, w) } else { (w, h) };
    let at = |line: usize, i: usize| -> usize {
        if horizontal {
            (line * w + i) * 4
        } else {
            (i * w + line) * 4
        }
    };
    let win = (2 * r + 1) as u32;
    let half = win / 2;
    for line in 0..lines {
        let mut sum = [0u32; 4];
        // The window starts centred on pixel 0; edges repeat the border.
        for k in 0..=2 * r {
            let i = (k as isize - r as isize).clamp(0, len as isize - 1) as usize;
            let p = at(line, i);
            for c in 0..4 {
                sum[c] += u32::from(src[p + c]);
            }
        }
        for i in 0..len {
            let p = at(line, i);
            for c in 0..4 {
                dst[p + c] = ((sum[c] + half) / win) as u8;
            }
            let out = at(line, i.saturating_sub(r));
            let inn = at(line, (i + r + 1).min(len - 1));
            for c in 0..4 {
                sum[c] = sum[c] + u32::from(src[inn + c]) - u32::from(src[out + c]);
            }
        }
    }
}

/// How [`composite_placed`] puts a layer down: an affine map of pixel
/// coordinates, an opacity, and two rectangles (exclusive ends).
#[derive(Clone, Copy, Debug)]
pub struct Placement {
    /// Forward map: `x' = m[0] x + m[2] y + m[4]`, `y' = m[1] x + m[3] y + m[5]`.
    pub m: [f64; 6],
    pub opacity: f64,
    /// The part of the source that exists; the rest is treated as empty.
    pub src: (f64, f64, f64, f64),
    /// The part of the destination that may be painted.
    pub clip: (f64, f64, f64, f64),
    /// Source pixels over which the edge of `src` fades, centred on it
    /// (#32); 0 cuts it hard.
    pub feather: f64,
}

/// The box of what is painted on a layer: [`ink_box`], public.
pub fn painted_box(buf: &[u8], w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
    ink_box(buf, w, h)
}

/// Composite `src` over `dst` (both `w` by `h`, premultiplied) moved by
/// the affine map in `place`, sampling bilinearly. Only the part of the
/// destination the mapped source box can reach is visited.
pub fn composite_placed(dst: &mut [u8], src: &[u8], w: usize, h: usize, place: &Placement) {
    let m = place.m;
    let det = m[0] * m[3] - m[1] * m[2];
    let op = place.opacity.clamp(0.0, 1.0);
    if det.abs() < 1e-9 || op <= 0.0 {
        return;
    }
    let (sx0, sy0, sx1, sy1) = place.src;
    if sx1 <= sx0 || sy1 <= sy0 {
        return;
    }
    // A feathered edge fades across `src`'s edge, over the feather's width
    // centred on it: what is read grows by half of it.
    let f = place.feather.max(0.0);
    let soft = f > 0.0;
    let (ex0, ey0, ex1, ey1) = if soft {
        let g = f / 2.0;
        (sx0 - g, sy0 - g, sx1 + g, sy1 + g)
    } else {
        (sx0, sy0, sx1, sy1)
    };
    // The destination box: the mapped corners of the source box.
    let corners = [(ex0, ey0), (ex1, ey0), (ex0, ey1), (ex1, ey1)]
        .map(|(x, y)| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]));
    let lo = |f: fn(&(f64, f64)) -> f64| corners.iter().map(f).fold(f64::INFINITY, f64::min);
    let hi = |f: fn(&(f64, f64)) -> f64| corners.iter().map(f).fold(f64::NEG_INFINITY, f64::max);
    let x0 = (lo(|c| c.0) - 1.0)
        .floor()
        .max(place.clip.0.floor())
        .max(0.0) as usize;
    let y0 = (lo(|c| c.1) - 1.0)
        .floor()
        .max(place.clip.1.floor())
        .max(0.0) as usize;
    let x1 = ((hi(|c| c.0) + 1.0)
        .ceil()
        .min(place.clip.2.ceil())
        .min(w as f64))
    .max(0.0) as usize;
    let y1 = ((hi(|c| c.1) + 1.0)
        .ceil()
        .min(place.clip.3.ceil())
        .min(h as f64))
    .max(0.0) as usize;
    // Inverse map.
    let inv = [m[3] / det, -m[1] / det, -m[2] / det, m[0] / det];
    let (ix0, iy0) = (ex0.floor().max(0.0) as i64, ey0.floor().max(0.0) as i64);
    let (ix1, iy1) = (
        (ex1.ceil() as i64).min(w as i64),
        (ey1.ceil() as i64).min(h as i64),
    );
    // How much of a source point is shown, by its distance outside `src`
    // (negative inside): a half at the edge, all of it half a feather in.
    let shown = |u: f64, v: f64| -> f64 {
        let ramp = |d: f64| {
            let t = (0.5 - d / f).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        ramp((sx0 - u).max(u - sx1)) * ramp((sy0 - v).max(v - sy1))
    };
    let texel = |x: i64, y: i64| -> [f64; 4] {
        if x < ix0 || y < iy0 || x >= ix1 || y >= iy1 {
            return [0.0; 4];
        }
        let k = (y as usize * w + x as usize) * 4;
        [
            f64::from(src[k]),
            f64::from(src[k + 1]),
            f64::from(src[k + 2]),
            f64::from(src[k + 3]),
        ]
    };
    for y in y0..y1 {
        for x in x0..x1 {
            let (px, py) = (x as f64 + 0.5 - m[4], y as f64 + 0.5 - m[5]);
            let u = inv[0] * px + inv[2] * py - 0.5;
            let v = inv[1] * px + inv[3] * py - 0.5;
            let (fu, fv) = (u.floor(), v.floor());
            let (a, b) = (u - fu, v - fv);
            let (iu, iv) = (fu as i64, fv as i64);
            let (p00, p10, p01, p11) = (
                texel(iu, iv),
                texel(iu + 1, iv),
                texel(iu, iv + 1),
                texel(iu + 1, iv + 1),
            );
            let opw = if soft {
                op * shown(u + 0.5, v + 0.5)
            } else {
                op
            };
            let mut s = [0.0f64; 4];
            for c in 0..4 {
                let top = p00[c] + (p10[c] - p00[c]) * a;
                let bot = p01[c] + (p11[c] - p01[c]) * a;
                s[c] = (top + (bot - top) * b) * opw;
            }
            if s[3] < 0.5 {
                continue;
            }
            let d = &mut dst[(y * w + x) * 4..(y * w + x) * 4 + 4];
            let inv_a = 1.0 - s[3] / 255.0;
            for c in 0..4 {
                d[c] = (s[c] + f64::from(d[c]) * inv_a).round().min(255.0) as u8;
            }
        }
    }
}

/// Whether any byte of `bytes` is not zero: an OR over 32-byte blocks,
/// which the compiler vectorises, rather than a test per byte.
fn any_set(bytes: &[u8]) -> bool {
    let (blocks, rest) = bytes.as_chunks::<32>();
    blocks.iter().any(|b| b.iter().fold(0, |a, v| a | v) != 0) || rest.iter().any(|v| *v != 0)
}

/// The index of the first pixel of a row (4 bytes a pixel) that is not
/// transparent black, and of the last.
fn inked_span(row: &[u8]) -> Option<(usize, usize)> {
    const B: usize = 32;
    let first =
        (0..row.len().div_ceil(B)).find(|k| any_set(&row[k * B..((k + 1) * B).min(row.len())]))?;
    let last = (first..row.len().div_ceil(B))
        .rev()
        .find(|k| any_set(&row[k * B..((k + 1) * B).min(row.len())]))?;
    let block = |k: usize| k * B..((k + 1) * B).min(row.len());
    let a = row[block(first)].iter().position(|v| *v != 0)? + first * B;
    let b = row[block(last)].iter().rposition(|v| *v != 0)? + last * B;
    Some((a / 4, b / 4))
}

/// The smallest rectangle holding every pixel that is not fully
/// transparent black, as `(x0, y0, x1, y1)` with exclusive ends.
fn ink_box(buf: &[u8], w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
    let row = |y: usize| &buf[y * w * 4..(y + 1) * w * 4];
    let y0 = (0..h).find(|y| any_set(row(*y)))?;
    let y1 = (y0..h).rev().find(|y| any_set(row(*y)))? + 1;
    let (mut x0, mut x1) = (w, 0);
    for y in y0..y1 {
        if let Some((a, b)) = inked_span(row(y)) {
            x0 = x0.min(a);
            x1 = x1.max(b + 1);
        }
    }
    Some((x0, y0, x1, y1))
}

/// [`ink_box`] as `[x0, y0, x1, y1]`, or none when nothing is painted.
pub fn ink_area(buf: &[u8], w: usize, h: usize) -> Option<[usize; 4]> {
    ink_box(buf, w, h).map(|(x0, y0, x1, y1)| [x0, y0, x1, y1])
}

/// The overlap of two rectangles; empty ones come out as `[0, 0, 0, 0]`.
pub fn intersect(a: [usize; 4], b: [usize; 4]) -> [usize; 4] {
    let r = [
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ];
    if r[2] <= r[0] || r[3] <= r[1] {
        [0, 0, 0, 0]
    } else {
        r
    }
}

/// Zero the rectangle `area` of a canvas `w` pixels wide.
pub fn clear_area(buf: &mut [u8], w: usize, area: [usize; 4]) {
    let [x0, y0, x1, y1] = area;
    if x1 <= x0 {
        return;
    }
    for y in y0..y1 {
        buf[(y * w + x0) * 4..(y * w + x1) * 4].fill(0);
    }
}

/// The box radius of the three-box approximation to a Gaussian of
/// standard deviation `sigma` on a `w` by `h` image, or none when the
/// blur would change nothing.
fn box_radius(sigma: f64, w: usize, h: usize) -> Option<usize> {
    if !(sigma.is_finite() && sigma > 0.05) || w == 0 || h == 0 {
        return None;
    }
    // Three boxes of radius r have variance r(r+1): pick r to match sigma^2.
    let ideal = ((4.0 * sigma * sigma + 1.0).sqrt() - 1.0) / 2.0;
    Some((ideal.round() as usize).clamp(1, w.max(h)))
}

/// How many pixels three box passes of radius `r` spread light.
fn kernel_reach(r: usize) -> usize {
    3 * r
}

/// How far past a motion's box its source is read when the motion is
/// blurred by `sigma` pixels on a `w` by `h` image (#418): the old rule,
/// `ceil(3 sigma) + 1`, or the kernel's reach where that is further. The
/// kernel's radius is at least 1, so below a third of a pixel it spreads
/// three pixels where the old rule kept two; above that the old rule is
/// never shorter, so large blurs read the same box as before.
pub fn motion_reach(sigma: f64, w: usize, h: usize) -> f64 {
    if sigma.is_nan() || sigma <= 0.0 {
        return 0.0;
    }
    let spread = box_radius(sigma, w, h).map_or(0, kernel_reach);
    ((sigma * 3.0).ceil() + 1.0).max(spread as f64)
}

/// The part of a `w` by `h` image a blur of box radius `r` can change
/// when what is drawn lies in `ink`: `ink` grown by the kernel's reach
/// (three passes of `r`), on the image.
fn blur_reach(ink: [usize; 4], w: usize, h: usize, r: usize) -> [usize; 4] {
    let reach = kernel_reach(r);
    [
        ink[0].saturating_sub(reach),
        ink[1].saturating_sub(reach),
        (ink[2] + reach).min(w),
        (ink[3] + reach).min(h),
    ]
}

/// The three box-blur passes over a whole `w` by `h` image.
fn blur_passes(buf: &mut [u8], w: usize, h: usize, r: usize, scratch: &mut Vec<u8>) {
    scratch.resize(buf.len(), 0);
    for _ in 0..3 {
        box_pass(buf, scratch, w, h, r, true);
        box_pass(scratch, buf, w, h, r, false);
    }
}

/// Copy the rectangle `area` out of a canvas `w` pixels wide, rows packed.
fn copy_area(buf: &[u8], w: usize, area: [usize; 4], out: &mut Vec<u8>) {
    let [x0, y0, x1, y1] = area;
    let cw = x1 - x0;
    out.clear();
    out.resize(cw * (y1 - y0) * 4, 0);
    for y in y0..y1 {
        let src = (y * w + x0) * 4;
        out[(y - y0) * cw * 4..(y - y0 + 1) * cw * 4].copy_from_slice(&buf[src..src + cw * 4]);
    }
}

/// Blur `buf` in place with an approximately Gaussian kernel of standard
/// deviation `sigma` pixels: three box blurs, the classic approximation.
/// `scratch` is reused between calls and resized as needed.
///
/// Only the part of the image the blur can change is processed: the box
/// around what is drawn, grown by the kernel's reach. A layer with one
/// small bright thing on it costs a fraction of a full frame.
pub fn blur(buf: &mut [u8], w: usize, h: usize, sigma: f64, scratch: &mut Vec<u8>) {
    if let Some(ink) = ink_area(buf, w, h) {
        blur_within(buf, w, h, sigma, scratch, ink);
    }
}

/// [`blur`] when every pixel outside `ink` is already known to be
/// transparent black (`ink` may be larger than what is drawn). Returns the
/// rectangle it may have written: outside it, `buf` is still transparent.
pub fn blur_within(
    buf: &mut [u8],
    w: usize,
    h: usize,
    sigma: f64,
    scratch: &mut Vec<u8>,
    ink: [usize; 4],
) -> [usize; 4] {
    let Some(r) = box_radius(sigma, w, h) else {
        return ink;
    };
    let area = blur_reach(ink, w, h, r);
    let [x0, y0, x1, y1] = area;
    let (cw, ch) = (x1 - x0, y1 - y0);
    if cw == w && ch == h {
        blur_passes(buf, w, h, r, scratch);
        return area;
    }
    // Work on a copy of the region. Its edges are transparent (the region
    // was grown by the kernel's reach), so repeating the border there is
    // the same as the transparency beyond it; where the region meets the
    // image's own edge it repeats that edge, as the full blur does.
    let mut region = Vec::new();
    copy_area(buf, w, area, &mut region);
    blur_passes(&mut region, cw, ch, r, scratch);
    for y in 0..ch {
        let dst = ((y0 + y) * w + x0) * 4;
        buf[dst..dst + cw * 4].copy_from_slice(&region[y * cw * 4..(y + 1) * cw * 4]);
    }
    area
}

/// Confine `buf` to a clip: scale every pixel by its coverage in `alpha`
/// (one byte a pixel), zero outside `support` (x0, y0, x1, y1). Only the
/// rectangle `within` is visited: the caller knows `buf` is transparent
/// black outside it.
pub fn mask_multiply(
    buf: &mut [u8],
    w: usize,
    alpha: &[u8],
    support: [usize; 4],
    within: [usize; 4],
) {
    let [wx0, wy0, wx1, wy1] = within;
    if wx1 <= wx0 {
        return;
    }
    let [x0, y0, x1, y1] = support;
    for y in wy0..wy1 {
        let row = &mut buf[y * w * 4..(y + 1) * w * 4];
        let keep = intersect([x0, y0, x1, y1], [wx0, y, wx1, y + 1]);
        if keep[2] <= keep[0] {
            row[wx0 * 4..wx1 * 4].fill(0);
            continue;
        }
        row[wx0 * 4..keep[0] * 4].fill(0);
        row[keep[2] * 4..wx1 * 4].fill(0);
        let a = &alpha[y * w..(y + 1) * w];
        for x in keep[0]..keep[2] {
            let k = u32::from(a[x]);
            if k == 255 {
                continue;
            }
            for c in &mut row[x * 4..x * 4 + 4] {
                *c = mul255(u32::from(*c), k) as u8;
            }
        }
    }
}

/// Where a clip covers a pixel, the effect's result; where it does not,
/// the pixel as it was (`orig`); in between, a mix by coverage. For an
/// effect run on a canvas that has things outside the clip to keep.
pub fn mask_mix(buf: &mut [u8], orig: &[u8], alpha: &[u8]) {
    for ((p, o), a) in buf
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(orig.as_chunks::<4>().0)
        .zip(alpha)
    {
        match *a {
            255 => {}
            0 => p.copy_from_slice(o),
            k => {
                let k = u32::from(k);
                for (c, oc) in p.iter_mut().zip(o) {
                    let v = mul255(u32::from(*c), k) + mul255(u32::from(*oc), 255 - k);
                    *c = v.min(255) as u8;
                }
            }
        }
    }
}

/// How [`soften_mask`] reshapes a mask's edge, in canvas pixels (#32).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoftEdge {
    /// The width over which the edge goes from nothing to full, centred on
    /// it; 0 keeps it as drawn.
    pub feather: f64,
    /// How far the edge wanders either way, by a noise fixed to the
    /// canvas; 0 keeps it straight.
    pub ragged: f64,
    pub seed: u32,
}

/// Three box passes of radius `r` along one line of a one-byte mask,
/// repeating its ends (a Gaussian-like blur of the line). `tmp` is scratch.
fn box3_line(line: &mut [u8], r: usize, tmp: &mut Vec<u8>) {
    let len = line.len();
    if len == 0 {
        return;
    }
    let win = (2 * r + 1) as u32;
    let half = win / 2;
    for _ in 0..3 {
        tmp.clear();
        tmp.extend_from_slice(line);
        let at = |i: isize| u32::from(tmp[i.clamp(0, len as isize - 1) as usize]);
        let mut sum: u32 = (-(r as isize)..=r as isize).map(at).sum();
        for (i, out) in line.iter_mut().enumerate() {
            *out = ((sum + half) / win) as u8;
            let i = i as isize;
            sum = sum + at(i + r as isize + 1) - at(i - r as isize);
        }
    }
}

/// `support` grown by `by` pixels on every side, on the canvas.
fn grown(support: [usize; 4], by: usize, w: usize, h: usize) -> [usize; 4] {
    [
        support[0].saturating_sub(by),
        support[1].saturating_sub(by),
        (support[2] + by).min(w),
        (support[3] + by).min(h),
    ]
}

/// A hash of a lattice point to -1..1.
fn lattice(ix: i64, iy: i64, seed: u32) -> f64 {
    let mut z = (ix as u32).wrapping_mul(0x8DA6_B343)
        ^ (iy as u32).wrapping_mul(0xD816_3841)
        ^ seed.wrapping_mul(0xCB1A_B31F);
    z ^= z >> 13;
    z = z.wrapping_mul(0x5BD1_E995);
    z ^= z >> 15;
    f64::from(z) / f64::from(u32::MAX) * 2.0 - 1.0
}

/// Smooth value noise in -1..1 at (x, y) in lattice cells. Integer hashing
/// and plain arithmetic only, so every platform (and wasm) agrees.
fn value_noise(x: f64, y: f64, seed: u32) -> f64 {
    let (fx, fy) = (x.floor(), y.floor());
    let (ix, iy) = (fx as i64, fy as i64);
    let fade = |t: f64| t * t * (3.0 - 2.0 * t);
    let (a, b) = (fade(x - fx), fade(y - fy));
    let top = lattice(ix, iy, seed) + (lattice(ix + 1, iy, seed) - lattice(ix, iy, seed)) * a;
    let bot =
        lattice(ix, iy + 1, seed) + (lattice(ix + 1, iy + 1, seed) - lattice(ix, iy + 1, seed)) * a;
    top + (bot - top) * b
}

/// Two octaves of [`value_noise`], `cell` pixels to the large one,
/// stretched so the edge uses most of its -1..1 range.
fn ragged_noise(x: f64, y: f64, cell: f64, seed: u32) -> f64 {
    let n = 0.65 * value_noise(x / cell, y / cell, seed)
        + 0.35
            * value_noise(
                x * 3.0 / cell + 0.37,
                y * 3.0 / cell + 0.71,
                seed ^ 0x9E37_79B9,
            );
    (n * 1.6).clamp(-1.0, 1.0)
}

/// Soften a coverage mask (one byte a pixel, `w` by `h`, 0 outside
/// `support`) in place: blur it by `edge.feather`, then move its edge by
/// up to `edge.ragged` with a noise fixed to the canvas (across by the
/// row, down by the column, so a straight front keeps its shape as it
/// moves). Moving reads the
/// mask at a displaced point, so it is pointwise: masks that tile the
/// canvas still tile it once each is moved, and with no feather a mask of
/// whole pixels stays one. Returns the new support.
pub fn soften_mask(
    alpha: &mut [u8],
    w: usize,
    h: usize,
    support: [usize; 4],
    edge: &SoftEdge,
    scratch: &mut Vec<u8>,
) -> [usize; 4] {
    let mut support = support;
    if support[2] <= support[0] || support[3] <= support[1] {
        return [0, 0, 0, 0];
    }
    let mut tmp = Vec::new();
    // Feather: three box passes each way, whose spread (sigma) puts most
    // of the ramp (about 3.3 sigma) inside the feather's width.
    if let Some(r) = box_radius(edge.feather / 3.3, w, h).filter(|_| edge.feather > 0.0) {
        let area = grown(support, kernel_reach(r) + 1, w, h);
        let [x0, y0, x1, y1] = area;
        for y in y0..y1 {
            box3_line(&mut alpha[y * w + x0..y * w + x1], r, &mut tmp);
        }
        let mut col = Vec::with_capacity(y1 - y0);
        for x in x0..x1 {
            col.clear();
            col.extend((y0..y1).map(|y| alpha[y * w + x]));
            box3_line(&mut col, r, &mut tmp);
            for (y, v) in (y0..y1).zip(&col) {
                alpha[y * w + x] = *v;
            }
        }
        support = area;
    }
    // Ragged: read the mask a noise's distance away.
    if edge.ragged > 0.0 {
        let reach = edge.ragged.ceil() as usize + 1;
        let area = grown(support, reach, w, h);
        scratch.clear();
        scratch.extend_from_slice(alpha);
        let src = &scratch[..];
        let cell = (3.0 * edge.ragged).max(4.0);
        let (sx, sy) = (edge.seed, edge.seed.wrapping_add(0x68E3_1DA4));
        let nearest = edge.feather <= 0.0;
        let read = |x: i64, y: i64| -> f64 {
            let x = x.clamp(0, w as i64 - 1) as usize;
            let y = y.clamp(0, h as i64 - 1) as usize;
            f64::from(src[y * w + x])
        };
        const TILE: usize = 16;
        let [ax0, ay0, ax1, ay1] = area;
        // Across x the shift depends on the row alone, down y on the
        // column alone: an upright or level edge keeps its shape as it
        // travels across the canvas, rather than crawling (#32).
        let shift_x: Vec<f64> = (0..h)
            .map(|y| edge.ragged * ragged_noise(0.5, y as f64 + 0.5, cell, sx))
            .collect();
        let shift_y: Vec<f64> = (0..w)
            .map(|x| edge.ragged * ragged_noise(x as f64 + 0.5, 0.5, cell, sy))
            .collect();
        for ty in (ay0..ay1).step_by(TILE) {
            for tx in (ax0..ax1).step_by(TILE) {
                let tile = [tx, ty, (tx + TILE).min(ax1), (ty + TILE).min(ay1)];
                // Where everything the tile can read is one value, moving
                // the reads changes nothing.
                let [gx0, gy0, gx1, gy1] = grown(tile, reach + 1, w, h);
                let first = src[gy0 * w + gx0];
                if (gy0..gy1).all(|y| src[y * w + gx0..y * w + gx1].iter().all(|v| *v == first)) {
                    continue;
                }
                for y in tile[1]..tile[3] {
                    for x in tile[0]..tile[2] {
                        let px = x as f64 + shift_x[y];
                        let py = y as f64 + shift_y[x];
                        let v = if nearest {
                            read(px.round() as i64, py.round() as i64)
                        } else {
                            let (fx, fy) = (px.floor(), py.floor());
                            let (a, b) = (px - fx, py - fy);
                            let (ix, iy) = (fx as i64, fy as i64);
                            let top = read(ix, iy) + (read(ix + 1, iy) - read(ix, iy)) * a;
                            let bot =
                                read(ix, iy + 1) + (read(ix + 1, iy + 1) - read(ix, iy + 1)) * a;
                            top + (bot - top) * b
                        };
                        alpha[y * w + x] = v.round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
        support = area;
    }
    support
}

/// Scale `buf` by a mask (one byte a pixel) within `within`, the rectangle
/// outside which `buf` is transparent; with `outside`, by what the mask
/// leaves out (255 minus it). Returns the rectangle that may still hold
/// paint.
pub fn mask_apply(
    buf: &mut [u8],
    w: usize,
    alpha: &[u8],
    support: [usize; 4],
    within: [usize; 4],
    outside: bool,
) -> [usize; 4] {
    if !outside {
        mask_multiply(buf, w, alpha, support, within);
        return intersect(within, support);
    }
    let [x0, y0, x1, y1] = intersect(within, support);
    for y in y0..y1 {
        for x in x0..x1 {
            let k = 255 - u32::from(alpha[y * w + x]);
            if k == 255 {
                continue;
            }
            for c in &mut buf[(y * w + x) * 4..(y * w + x) * 4 + 4] {
                *c = mul255(u32::from(*c), k) as u8;
            }
        }
    }
    within
}

/// Add a blurred copy of `buf` back onto itself, `strength` times: a glow
/// around everything bright. `strength` 1 is a full-strength halo.
pub fn glow(buf: &mut [u8], w: usize, h: usize, sigma: f64, strength: f64, scratch: &mut Vec<u8>) {
    if let Some(ink) = ink_area(buf, w, h) {
        glow_within(buf, w, h, sigma, strength, scratch, ink);
    }
}

/// [`glow`] when every pixel outside `ink` is already known to be
/// transparent black. Only the halo's reach is copied, blurred and added
/// back. Returns the rectangle it may have written.
pub fn glow_within(
    buf: &mut [u8],
    w: usize,
    h: usize,
    sigma: f64,
    strength: f64,
    scratch: &mut Vec<u8>,
    ink: [usize; 4],
) -> [usize; 4] {
    // With no blur the halo is the drawing itself, which lies in `ink`.
    let area = box_radius(sigma, w, h).map_or(ink, |r| blur_reach(ink, w, h, r));
    let [x0, y0, x1, y1] = area;
    let (cw, ch) = (x1 - x0, y1 - y0);
    let mut halo = Vec::new();
    copy_area(buf, w, area, &mut halo);
    if let Some(r) = box_radius(sigma, w, h) {
        // The radius is the whole image's, as `blur` picks it.
        blur_passes(&mut halo, cw, ch, r, scratch);
    }
    for y in 0..ch {
        let row = &mut buf[((y0 + y) * w + x0) * 4..((y0 + y) * w + x1) * 4];
        let hrow = &halo[y * cw * 4..(y + 1) * cw * 4];
        composite(row, hrow, strength, Blend::Add);
        if strength > 1.0 {
            composite(row, hrow, strength - 1.0, Blend::Add);
        }
    }
    area
}

/// Sums frames to average them: motion blur by temporal supersampling.
#[derive(Default)]
pub struct Accumulator {
    sum: Vec<u32>,
    count: u32,
}

impl Accumulator {
    pub fn clear(&mut self, len: usize) {
        self.sum.clear();
        self.sum.resize(len, 0);
        self.count = 0;
    }

    pub fn add(&mut self, frame: &[u8]) {
        debug_assert_eq!(frame.len(), self.sum.len());
        for (s, p) in self.sum.iter_mut().zip(frame) {
            *s += u32::from(*p);
        }
        self.count += 1;
    }

    /// The average of the frames added, written into `out`.
    pub fn resolve(&self, out: &mut Vec<u8>) {
        let n = self.count.max(1);
        out.clear();
        out.extend(self.sum.iter().map(|s| ((s + n / 2) / n) as u8));
    }
}

/// Premultiplied pixels as straight (unassociated) RGBA.
pub fn to_straight(premul: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(premul.len());
    for p in premul.as_chunks::<4>().0 {
        let a = u32::from(p[3]);
        if a == 255 || a == 0 {
            out.extend_from_slice(p);
        } else {
            let un = |c: u8| ((u32::from(c) * 255 + a / 2) / a).min(255) as u8;
            out.extend_from_slice(&[un(p[0]), un(p[1]), un(p[2]), p[3]]);
        }
    }
    out
}

/// Premultiplied pixels flattened onto an opaque `matte` colour, written
/// into `out` as opaque RGBA: what a video encoder is fed.
pub fn flatten_onto(premul: &[u8], matte: [u8; 3], out: &mut Vec<u8>) {
    out.clear();
    out.reserve(premul.len());
    for p in premul.as_chunks::<4>().0 {
        if p[3] == 255 {
            out.extend_from_slice(p);
        } else {
            let inv = 255 - u32::from(p[3]);
            out.extend_from_slice(&[
                (u32::from(p[0]) + mul255(u32::from(matte[0]), inv)).min(255) as u8,
                (u32::from(p[1]) + mul255(u32::from(matte[1]), inv)).min(255) as u8,
                (u32::from(p[2]) + mul255(u32::from(matte[2]), inv)).min(255) as u8,
                255,
            ]);
        }
    }
}

/// Scale an image down to `dw`x`dh` by averaging the source pixels each
/// destination pixel covers (a box filter; fine for thumbnails).
pub fn downscale(src: &[u8], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<u8> {
    let mut out = vec![0u8; dw * dh * 4];
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 {
        return out;
    }
    for dy in 0..dh {
        let y0 = dy * sh / dh;
        let y1 = (((dy + 1) * sh).div_ceil(dh)).clamp(y0 + 1, sh);
        for dx in 0..dw {
            let x0 = dx * sw / dw;
            let x1 = (((dx + 1) * sw).div_ceil(dw)).clamp(x0 + 1, sw);
            let mut sum = [0u32; 4];
            for y in y0..y1 {
                let row = &src[(y * sw + x0) * 4..(y * sw + x1) * 4];
                for p in row.as_chunks::<4>().0 {
                    for c in 0..4 {
                        sum[c] += u32::from(p[c]);
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            let o = (dy * dw + dx) * 4;
            for c in 0..4 {
                out[o + c] = ((sum[c] + n / 2) / n) as u8;
            }
        }
    }
    out
}

/// Summary statistics of a frame, cheap enough to compute for every frame:
/// what an agent checks before looking at pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stats {
    /// Mean of each straight colour channel over the frame, 0..=1, as seen
    /// over the matte.
    pub mean_rgb: [f64; 3],
    /// Mean luma (Rec. 709 weights on the gamma-encoded values), 0..=1.
    pub luma: f64,
    /// The fraction of pixels that differ from the frame's most common
    /// colour by more than a small threshold: how much of the frame is
    /// "something". Near 0 means a blank or flat frame.
    pub coverage: f64,
    /// Bounding box of those pixels, `[x0, y0, x1, y1]` in pixels with y
    /// down, or `None` when the frame is flat.
    pub bbox: Option<[u32; 4]>,
}

/// Compute [`Stats`] for an opaque RGBA frame (after [`flatten_onto`]).
pub fn stats(rgba: &[u8], w: usize, h: usize) -> Stats {
    let n = (w * h).max(1);
    // The most common colour, by a coarse 4-bit-per-channel histogram.
    let mut hist = vec![0u32; 4096];
    let mut sum = [0u64; 3];
    for p in rgba.as_chunks::<4>().0 {
        hist[(usize::from(p[0] >> 4) << 8)
            | (usize::from(p[1] >> 4) << 4)
            | usize::from(p[2] >> 4)] += 1;
        for c in 0..3 {
            sum[c] += u64::from(p[c]);
        }
    }
    let mode = hist
        .iter()
        .enumerate()
        .max_by_key(|(_, c)| **c)
        .map_or(0, |(i, _)| i);
    let (mut covered, mut bbox) = (0usize, None::<[u32; 4]>);
    for (i, p) in rgba.as_chunks::<4>().0.iter().enumerate() {
        let bin =
            (usize::from(p[0] >> 4) << 8) | (usize::from(p[1] >> 4) << 4) | usize::from(p[2] >> 4);
        if bin != mode {
            covered += 1;
            let (x, y) = ((i % w) as u32, (i / w) as u32);
            bbox = Some(match bbox {
                None => [x, y, x + 1, y + 1],
                Some(b) => [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)],
            });
        }
    }
    let mean = |c: usize| sum[c] as f64 / (n as f64 * 255.0);
    Stats {
        mean_rgb: [mean(0), mean(1), mean(2)],
        luma: 0.2126 * mean(0) + 0.7152 * mean(1) + 0.0722 * mean(2),
        coverage: covered as f64 / n as f64,
        bbox,
    }
}

/// How different two frames are: the mean absolute difference per channel,
/// 0..=1. Zero for identical frames. Used to judge temporal continuity (a
/// spike between consecutive frames is a cut or a pop).
pub fn difference(a: &[u8], b: &[u8]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 1.0;
    }
    let total: u64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| u64::from(x.abs_diff(*y)))
        .sum();
    total as f64 / (a.len() as f64 * 255.0)
}

/// Tiles of `tile` pixels across a `w` by `h` frame, row by row; the last
/// column and row are partial when `tile` does not divide the size.
/// Returns (columns, rows).
pub fn tile_grid(w: usize, h: usize, tile: usize) -> (usize, usize) {
    let tile = tile.max(1);
    (w.div_ceil(tile), h.div_ceil(tile))
}

/// [`difference`] per tile: the mean absolute difference per channel of
/// each `tile`-pixel square between two RGBA frames of `w` by `h`, in the
/// order [`tile_grid`] describes. Empty if the frames do not match the size.
pub fn tile_differences(a: &[u8], b: &[u8], w: usize, h: usize, tile: usize) -> Vec<f32> {
    if a.len() != w * h * 4 || b.len() != a.len() || a.is_empty() {
        return Vec::new();
    }
    let tile = tile.max(1);
    let (cols, rows) = tile_grid(w, h, tile);
    let mut sums = vec![0u64; cols * rows];
    for y in 0..h {
        let row = (y / tile) * cols;
        for tx in 0..cols {
            let (x0, x1) = (tx * tile, ((tx + 1) * tile).min(w));
            let span = (y * w + x0) * 4..(y * w + x1) * 4;
            let d: u32 = a[span.clone()]
                .iter()
                .zip(&b[span])
                .map(|(p, q)| u32::from(p.abs_diff(*q)))
                .sum();
            sums[row + tx] += u64::from(d);
        }
    }
    sums.iter()
        .enumerate()
        .map(|(i, s)| {
            let (cx, cy) = (i % cols, i / cols);
            let px = ((cx + 1) * tile).min(w) - cx * tile;
            let py = ((cy + 1) * tile).min(h) - cy * tile;
            (*s as f64 / ((px * py) as f64 * 4.0 * 255.0)) as f32
        })
        .collect()
}

/// The least change of a tile that is one ([`pop_tiles`]).
pub const MIN_CHANGE: f32 = 0.04;

/// A pop is a spike in time: a tile whose change between two frames is far
/// above the same tile's change in the pairs either side. `before`, `at`
/// and `after` are [`tile_differences`] of three consecutive frame pairs;
/// the result lists the tiles of `at` that spike.
///
/// A tile spikes when its change is at least `MIN_CHANGE` and exceeds
/// `RATIO` times the larger of its two neighbours' changes, by at least
/// `MIN_CHANGE` again. Steady motion changes a tile about as much in every
/// pair, so it never spikes; a fast object that crosses a tile within a
/// frame changes it in two adjacent pairs, each the other's neighbour; and
/// a fade grows from pair to pair. Only a change that is there for one
/// pair, and not the next or the last, is a pop.
pub fn pop_tiles(before: &[f32], at: &[f32], after: &[f32]) -> Vec<usize> {
    const RATIO: f32 = 4.0;
    if before.len() != at.len() || after.len() != at.len() {
        return Vec::new();
    }
    (0..at.len())
        .filter(|&i| {
            let around = before[i].max(after[i]);
            at[i] >= MIN_CHANGE && at[i] >= RATIO * around && at[i] - around >= MIN_CHANGE
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_composite_is_source_over() {
        let mut dst = vec![255, 0, 0, 255];
        composite(&mut dst, &[0, 0, 255, 255], 1.0, Blend::Normal);
        assert_eq!(dst, [0, 0, 255, 255]);
        let mut dst = vec![255, 0, 0, 255];
        composite(&mut dst, &[0, 0, 255, 255], 0.5, Blend::Normal);
        assert_eq!(dst, [127, 0, 128, 255]);
        // Onto transparent: the layer itself, scaled by opacity, premultiplied.
        let mut dst = vec![0, 0, 0, 0];
        composite(&mut dst, &[0, 200, 0, 200], 0.5, Blend::Normal);
        assert_eq!(dst, [0, 100, 0, 100]);
        // Opacity 0 leaves the destination alone.
        let mut dst = vec![1, 2, 3, 255];
        composite(&mut dst, &[9, 9, 9, 255], 0.0, Blend::Normal);
        assert_eq!(dst, [1, 2, 3, 255]);
    }

    #[test]
    fn blend_modes() {
        let mut d = vec![100, 100, 100, 255];
        composite(&mut d, &[200, 50, 0, 255], 1.0, Blend::Add);
        assert_eq!(d, [255, 150, 100, 255]);
        let mut d = vec![128, 128, 128, 255];
        composite(&mut d, &[128, 0, 255, 255], 1.0, Blend::Screen);
        assert_eq!(d, [192, 128, 255, 255]);
        let mut d = vec![128, 128, 128, 255];
        composite(&mut d, &[128, 0, 255, 255], 1.0, Blend::Multiply);
        assert_eq!(d, [64, 0, 128, 255]);
        // Multiply by a transparent source changes nothing.
        let mut d = vec![128, 128, 128, 255];
        composite(&mut d, &[0, 0, 0, 0], 1.0, Blend::Multiply);
        assert_eq!(d, [128, 128, 128, 255]);
        for name in Blend::NAMES {
            assert!(Blend::from_name(name).is_some());
        }
        assert!(Blend::from_name("dodge").is_none());
    }

    #[test]
    fn every_blend_keeps_pixels_premultiplied() {
        let vals = [0u8, 1, 64, 127, 128, 200, 255];
        for blend in [Blend::Normal, Blend::Add, Blend::Screen, Blend::Multiply] {
            for &da in &vals {
                for &sa in &vals {
                    for &op in &[0.3, 1.0] {
                        let mut d = vec![da, da / 2, 0, da];
                        composite(&mut d, &[sa, 0, sa / 3, sa], op, blend);
                        assert!(
                            d[0] <= d[3] && d[1] <= d[3] && d[2] <= d[3],
                            "{blend:?} {d:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn blur_preserves_flat_images_and_total_light() {
        let (w, h) = (32, 24);
        let mut flat = vec![77u8; w * h * 4];
        let mut scratch = Vec::new();
        blur(&mut flat, w, h, 3.0, &mut scratch);
        assert!(flat.iter().all(|b| *b == 77));

        let mut img = vec![0u8; w * h * 4];
        let centre = (12 * w + 16) * 4;
        img[centre..centre + 4].copy_from_slice(&[255, 255, 255, 255]);
        blur(&mut img, w, h, 2.0, &mut scratch);
        assert!(img[centre] < 60, "the spike spread: {}", img[centre]);
        assert!(
            img[centre] > img[centre + 4 * 3],
            "and still peaks at the centre"
        );
        // Symmetric left/right and up/down.
        assert_eq!(img[centre - 8], img[centre + 8]);
        assert_eq!(img[centre - 2 * w * 4], img[centre + 2 * w * 4]);
        // Sigma 0 is the identity.
        let before = img.clone();
        blur(&mut img, w, h, 0.0, &mut scratch);
        assert_eq!(img, before);
    }

    #[test]
    fn blurring_a_region_equals_blurring_the_whole_image() {
        // A small subject off-centre, and one touching an edge: the cropped
        // blur must give the bytes a full-frame blur gives.
        let (w, h) = (96, 64);
        for (sx, sy) in [(40usize, 30usize), (0, 10), (90, 60)] {
            let mut img = vec![0u8; w * h * 4];
            for y in sy..(sy + 5).min(h) {
                for x in sx..(sx + 6).min(w) {
                    img[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[200, 120, 40, 255]);
                }
            }
            let mut whole = img.clone();
            let mut scratch = Vec::new();
            let r = 2usize; // sigma 2.5 -> box radius 2
            whole_blur(&mut whole, w, h, r, &mut scratch);
            blur(&mut img, w, h, 2.5, &mut scratch);
            assert_eq!(img, whole, "subject at {sx},{sy}");
        }
        // An empty layer stays empty and costs nothing.
        let mut empty = vec![0u8; w * h * 4];
        blur(&mut empty, w, h, 4.0, &mut Vec::new());
        assert!(empty.iter().all(|b| *b == 0));
    }

    fn whole_blur(buf: &mut [u8], w: usize, h: usize, r: usize, scratch: &mut Vec<u8>) {
        blur_passes(buf, w, h, r, scratch);
    }

    /// A `w` by `h` layer, transparent but for a few translucent blocks
    /// (premultiplied) at `(x, y, side)`.
    fn blocks(w: usize, h: usize, at: &[(usize, usize, usize)]) -> Vec<u8> {
        let mut img = vec![0u8; w * h * 4];
        for (n, &(sx, sy, side)) in at.iter().enumerate() {
            let a = [255u8, 180, 90][n % 3];
            for y in sy..(sy + side).min(h) {
                for x in sx..(sx + side).min(w) {
                    img[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[
                        a,
                        a / 2,
                        a / 3,
                        a,
                    ]);
                }
            }
        }
        img
    }

    /// The glow as it was first written: a whole-canvas copy, blurred, and
    /// added back over the whole canvas.
    fn whole_glow(buf: &mut [u8], w: usize, h: usize, sigma: f64, strength: f64) {
        let mut halo = buf.to_vec();
        if let Some(r) = box_radius(sigma, w, h) {
            whole_blur(&mut halo, w, h, r, &mut Vec::new());
        }
        composite(buf, &halo, strength, Blend::Add);
        if strength > 1.0 {
            composite(buf, &halo, strength - 1.0, Blend::Add);
        }
    }

    #[test]
    fn the_ink_box_is_the_painted_pixels() {
        let (w, h) = (100, 40);
        assert_eq!(ink_area(&vec![0u8; w * h * 4], w, h), None);
        for at in [
            vec![(0, 0, 1)],
            vec![(99, 39, 1)],
            vec![(7, 3, 2), (60, 30, 9)],
            vec![(31, 0, 1), (33, 39, 1)],
        ] {
            let img = blocks(w, h, &at);
            let naive = {
                let ink = |x: usize, y: usize| img[(y * w + x) * 4..(y * w + x) * 4 + 4] != [0; 4];
                let (mut b, mut any) = ([w, h, 0, 0], false);
                for y in 0..h {
                    for x in 0..w {
                        if ink(x, y) {
                            any = true;
                            b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
                        }
                    }
                }
                any.then_some(b)
            };
            assert_eq!(ink_area(&img, w, h), naive, "{at:?}");
        }
        // A pixel with colour but no alpha (an additive one) counts.
        let mut img = vec![0u8; w * h * 4];
        img[(5 * w + 70) * 4 + 1] = 3;
        assert_eq!(ink_area(&img, w, h), Some([70, 5, 71, 6]));
    }

    #[test]
    fn bounded_glow_equals_the_whole_canvas_glow() {
        let (w, h) = (96, 64);
        for at in [
            vec![(40, 30, 6)],
            vec![(0, 10, 5), (88, 58, 8)],
            vec![(2, 2, 90)],
        ] {
            for (sigma, strength) in [(2.5, 1.0), (4.0, 1.6), (0.0, 0.7), (40.0, 2.0)] {
                let img = blocks(w, h, &at);
                let mut whole = img.clone();
                whole_glow(&mut whole, w, h, sigma, strength);
                let mut bounded = img.clone();
                let ink = ink_area(&img, w, h).unwrap();
                let area = glow_within(&mut bounded, w, h, sigma, strength, &mut Vec::new(), ink);
                assert_eq!(bounded, whole, "{at:?} sigma {sigma} strength {strength}");
                // Nothing outside the rectangle it returns.
                let mut outside = bounded.clone();
                clear_area(&mut outside, w, area);
                assert!(outside.iter().all(|b| *b == 0));
                // A box larger than the drawing gives the same bytes.
                let mut loose = img.clone();
                let big = [
                    ink[0].saturating_sub(5),
                    ink[1],
                    (ink[2] + 9).min(w),
                    ink[3],
                ];
                glow_within(&mut loose, w, h, sigma, strength, &mut Vec::new(), big);
                assert_eq!(loose, whole, "loose box, {at:?} sigma {sigma}");
            }
        }
    }

    #[test]
    fn a_motions_source_box_holds_the_whole_kernel_and_no_more_than_before() {
        // #418: the old rule, ceil(3 sigma) + 1, kept two pixels below a
        // third of a pixel, where the kernel spreads three.
        let old = |s: f64| (s * 3.0).ceil() + 1.0;
        assert_eq!(motion_reach(0.0, 64, 64), 0.0);
        assert_eq!(motion_reach(-1.0, 64, 64), 0.0);
        assert_eq!(motion_reach(f64::NAN, 64, 64), 0.0);
        // No blur is drawn at all up to 0.05: the old rule stands.
        assert_eq!(motion_reach(0.04, 64, 64), old(0.04));
        assert_eq!(motion_reach(0.05, 64, 64), old(0.05));
        for (w, h) in [(64, 64), (2, 1), (1, 1)] {
            for k in 1..=4000 {
                let s = f64::from(k) * 0.0025;
                let reach = motion_reach(s, w, h);
                let spread = box_radius(s, w, h).map_or(0, kernel_reach) as f64;
                assert!(reach >= spread, "sigma {s} on {w}x{h}: {reach} < {spread}");
                if s > 1.0 / 3.0 {
                    assert_eq!(reach, old(s), "sigma {s} on {w}x{h}: the box grew");
                }
            }
            for s in [1.0 / 3.0 + 1e-9, 2.0 / 3.0, 1.936, 1.937, 2.958, 2.959] {
                assert_eq!(motion_reach(s, w, h), old(s), "sigma {s}");
            }
        }
        // Just below a third of a pixel the box gains the kernel's third pixel.
        assert_eq!(motion_reach(0.06, 64, 64), 3.0);
        assert_eq!(motion_reach(1.0 / 3.0, 64, 64), 3.0);
        assert_eq!(old(1.0 / 3.0), 2.0);
    }

    #[test]
    fn bounded_blur_from_a_loose_box_equals_the_whole_blur() {
        let (w, h) = (96, 64);
        let img = blocks(w, h, &[(30, 20, 7), (50, 40, 3)]);
        let mut whole = img.clone();
        whole_blur(&mut whole, w, h, 2, &mut Vec::new());
        let mut loose = img.clone();
        let area = blur_within(&mut loose, w, h, 2.5, &mut Vec::new(), [20, 10, 70, 50]);
        assert_eq!(loose, whole);
        assert_eq!(area, [14, 4, 76, 56]);
    }

    #[test]
    fn compositing_an_area_equals_the_whole_canvas() {
        let (w, h) = (40, 30);
        let src = blocks(w, h, &[(5, 4, 6), (20, 18, 9)]);
        let mut under = vec![0u8; w * h * 4];
        for (k, p) in under.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let v = (k * 7 % 256) as u8;
            *p = [v / 2, v / 3, v / 4, v];
        }
        let area = ink_area(&src, w, h).unwrap();
        for blend in [Blend::Normal, Blend::Add, Blend::Screen, Blend::Multiply] {
            let mut whole = under.clone();
            composite(&mut whole, &src, 0.7, blend);
            let mut part = under.clone();
            composite_area(&mut part, &src, w, area, 0.7, blend);
            assert_eq!(part, whole, "{blend:?}");
        }
    }

    #[test]
    fn masking_an_area_equals_masking_the_whole_canvas() {
        let (w, h) = (40, 30);
        let img = blocks(w, h, &[(5, 4, 12), (20, 18, 9)]);
        let alpha: Vec<u8> = (0..w * h)
            .map(|k| {
                if (k % w) < 25 {
                    (k * 13 % 256) as u8
                } else {
                    0
                }
            })
            .collect();
        let support = [3, 2, 25, 26];
        let mut whole = img.clone();
        mask_multiply(&mut whole, w, &alpha, support, [0, 0, w, h]);
        let mut part = img.clone();
        mask_multiply(&mut part, w, &alpha, support, ink_area(&img, w, h).unwrap());
        assert_eq!(part, whole);
    }

    #[test]
    fn accumulator_averages() {
        let mut acc = Accumulator::default();
        acc.clear(4);
        acc.add(&[0, 100, 255, 255]);
        acc.add(&[100, 100, 0, 255]);
        let mut out = Vec::new();
        acc.resolve(&mut out);
        assert_eq!(out, [50, 100, 128, 255]);
    }

    #[test]
    fn straight_and_flatten() {
        assert_eq!(to_straight(&[100, 50, 0, 200]), [128, 64, 0, 200]);
        assert_eq!(to_straight(&[9, 8, 7, 255]), [9, 8, 7, 255]);
        let mut out = Vec::new();
        flatten_onto(&[100, 0, 0, 100, 5, 6, 7, 255], [0, 0, 255], &mut out);
        assert_eq!(out, [100, 0, 155, 255, 5, 6, 7, 255]);
    }

    #[test]
    fn downscale_averages_blocks() {
        // 4x2 -> 2x1: left block black, right block white.
        let mut src = vec![0u8; 4 * 2 * 4];
        for y in 0..2 {
            for x in 2..4 {
                src[(y * 4 + x) * 4..(y * 4 + x) * 4 + 4].copy_from_slice(&[255; 4]);
            }
        }
        for p in src.as_chunks_mut::<4>().0 {
            p[3] = 255;
        }
        assert_eq!(
            downscale(&src, 4, 2, 2, 1),
            [0, 0, 0, 255, 255, 255, 255, 255]
        );
        // Non-integer ratio covers every source pixel at least once.
        let d = downscale(&src, 4, 2, 3, 1);
        assert_eq!(d.len(), 12);
        assert_eq!((d[0], d[8]), (0, 255));
    }

    #[test]
    fn stats_find_the_subject() {
        let (w, h) = (10, 10);
        let mut img = vec![0u8; w * h * 4];
        for p in img.as_chunks_mut::<4>().0 {
            p.copy_from_slice(&[20, 20, 20, 255]);
        }
        for y in 2..5 {
            for x in 3..9 {
                img[(y * w + x) * 4..(y * w + x) * 4 + 3].copy_from_slice(&[255, 255, 255]);
            }
        }
        let s = stats(&img, w, h);
        assert_eq!(s.bbox, Some([3, 2, 9, 5]));
        assert!((s.coverage - 0.18).abs() < 1e-9);
        let flat = stats(&vec![255u8; 400], 10, 10);
        assert_eq!((flat.coverage, flat.bbox), (0.0, None));
        assert!((flat.luma - 1.0).abs() < 1e-9);
    }

    #[test]
    fn difference_metric() {
        assert_eq!(difference(&[0, 0, 0, 255], &[0, 0, 0, 255]), 0.0);
        assert_eq!(difference(&[0, 0, 0, 0], &[255, 255, 255, 255]), 1.0);
        assert_eq!(difference(&[0], &[0, 0]), 1.0);
    }

    /// A 32 by 16 frame, black, with a white square of `side` at (x, y).
    fn square(x: usize, y: usize, side: usize) -> Vec<u8> {
        let (w, h) = (32, 16);
        let mut img = vec![0u8; w * h * 4];
        for p in img.as_chunks_mut::<4>().0 {
            p[3] = 255;
        }
        for yy in y..y + side {
            for xx in x..x + side {
                img[(yy * w + xx) * 4..(yy * w + xx) * 4 + 3].copy_from_slice(&[255, 255, 255]);
            }
        }
        img
    }

    #[test]
    fn tile_differences_are_per_tile() {
        // Tiles of 8: a 4 by 4 square appears in the second tile of four.
        let (a, b) = (square(0, 0, 0), square(9, 1, 4));
        assert_eq!(tile_grid(32, 16, 8), (4, 2));
        let d = tile_differences(&a, &b, 32, 16, 8);
        assert_eq!(d.len(), 8);
        // 16 of 64 pixels flip, in three of four channels.
        assert!((d[1] - 16.0 / 64.0 * 0.75).abs() < 1e-6, "{d:?}");
        assert!(d.iter().enumerate().all(|(i, v)| i == 1 || *v == 0.0));
        assert!(tile_differences(&a, &b[1..], 32, 16, 8).is_empty());
    }

    #[test]
    fn a_pop_is_a_spike_in_time_not_a_big_change() {
        let spike = [0.0, 0.2, 0.0];
        let quiet = [0.0, 0.0, 0.0];
        // Nothing before, a jump, nothing after: a pop in tile 1.
        assert_eq!(pop_tiles(&quiet, &spike, &quiet), vec![1]);
        // The same change every pair is steady motion.
        assert!(pop_tiles(&spike, &spike, &spike).is_empty());
        // A change that grows (a fade) or dies away (the tail of a pop).
        assert!(pop_tiles(&quiet, &spike, &[0.0, 0.3, 0.0]).is_empty());
        assert!(pop_tiles(&[0.0, 0.3, 0.0], &spike, &quiet).is_empty());
        // Too small to matter, however sudden.
        assert!(pop_tiles(&quiet, &[0.0, 0.03, 0.0], &quiet).is_empty());
        // Beside a busy tile, a tile that jumps well clear of it still pops.
        let busy = [0.1, 0.0, 0.1];
        assert_eq!(pop_tiles(&busy, &[0.1, 0.5, 0.1], &busy), vec![1]);
        assert!(pop_tiles(&busy, &[0.1, 0.0, 0.1], &busy).is_empty());
    }
}
