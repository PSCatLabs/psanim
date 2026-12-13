//! `softclip` (#32): draw a procedure through the current path with a
//! soft or ragged edge. The prelude paints the path on a layer of its own
//! (`.softbegin` opens it), the engine keeps its coverage and softens it
//! (`.softmask`, which opens the body's layer), and the body's layer is
//! put down through that mask (`.softend`).

use pscat::Interp;
use pscat::PsError;
use pscat::host::Value;

use crate::ctx::{ClipMask, SoftClip};
use crate::ops::{Shared, begin_layer, fail, put_spare, refuse_unclosed_inside, reg};
use crate::raster::{self, Blend, SoftEdge};

const WHO: &str = "`softclip`";
const EXAMPLE: &str = "`12 { << /Alpha 0.5 >> begingroup ... endgroup } softclip`";

/// The spec: a feather, or `<< /Feather /Ragged /Seed /Outside >>`, in
/// canvas units.
fn parse(ctx: &Shared, v: Value) -> Result<(SoftEdge, bool), PsError> {
    let mut edge = SoftEdge {
        feather: 0.0,
        ragged: 0.0,
        seed: 0,
    };
    let mut outside = false;
    let num = |k: &str, v: &Value| -> Result<f64, PsError> {
        match v.as_f64() {
            Some(n) if n.is_finite() => Ok(n),
            _ => fail(
                ctx,
                PsError::Typecheck,
                format!("softclip: /{k} must be a number"),
            ),
        }
    };
    match v {
        Value::Dict(entries) => {
            for (k, v) in &entries {
                match k.as_str() {
                    "Feather" => edge.feather = num(k, v)?.max(0.0),
                    "Ragged" => edge.ragged = num(k, v)?.max(0.0),
                    "Seed" => edge.seed = num(k, v)? as i64 as u32,
                    "Outside" => outside = matches!(v, Value::Bool(true)),
                    other => {
                        return fail(
                            ctx,
                            PsError::Rangecheck,
                            format!(
                                "softclip: unknown key /{other}. Known: /Feather /Ragged /Seed /Outside"
                            ),
                        );
                    }
                }
            }
        }
        v => match v.as_f64() {
            Some(n) if n.is_finite() => edge.feather = n.max(0.0),
            _ => {
                return fail(
                    ctx,
                    PsError::Typecheck,
                    "softclip takes a feather or a dictionary, then a procedure: 12 { ... } softclip or << /Feather 12 /Ragged 6 >> { ... } softclip",
                );
            }
        },
    }
    Ok((edge, outside))
}

pub(crate) fn install(interp: &mut Interp, ctx: &Shared) {
    // spec .softbegin -   open the layer the path is painted on.
    reg(interp, ctx, ".softbegin", |i, ctx| {
        let spec = i.pop_value()?;
        let (edge, outside) = parse(ctx, spec)?;
        begin_layer(i, ctx, WHO, EXAMPLE)?;
        ctx.borrow_mut().soft.push(SoftClip {
            edge,
            outside,
            mask: None,
        });
        Ok(())
    });
    // - .softmask -   keep the painted path's coverage, softened, and open
    // the body's layer.
    reg(interp, ctx, ".softmask", |i, ctx| {
        let Some(below) = ctx.borrow_mut().layers.pop() else {
            return fail(ctx, PsError::Rangecheck, ".softmask without .softbegin");
        };
        let page = i.swap_canvas(below).map_err(|_| PsError::Rangecheck)?;
        let (w, h) = (page.width() as usize, page.height() as usize);
        let px = page.premultiplied_rgba8();
        let ink = raster::ink_area(px, w, h).unwrap_or([0, 0, 0, 0]);
        let (unit, scale) = {
            let c = ctx.borrow();
            (c.unit_scale(), c.px_scale)
        };
        let mut c = ctx.borrow_mut();
        let mut alpha = c.mask_pool.pop().unwrap_or_default();
        alpha.clear();
        alpha.resize(w * h, 0);
        let [x0, y0, x1, y1] = ink;
        for y in y0..y1 {
            let row = &px[(y * w + x0) * 4..(y * w + x1) * 4];
            for (a, p) in alpha[y * w + x0..y * w + x1]
                .iter_mut()
                .zip(row.as_chunks::<4>().0)
            {
                *a = p[3];
            }
        }
        let mut scratch = std::mem::take(&mut c.scratch);
        let Some(top) = c.soft.last_mut() else {
            drop(c);
            return fail(ctx, PsError::Rangecheck, ".softmask without .softbegin");
        };
        let k = unit * scale;
        let edge = SoftEdge {
            feather: top.edge.feather * k,
            ragged: top.edge.ragged * k,
            seed: top.edge.seed,
        };
        let support = raster::soften_mask(&mut alpha, w, h, ink, &edge, &mut scratch);
        top.mask = Some(ClipMask { alpha, support });
        c.scratch = scratch;
        drop(c);
        put_spare(ctx, page, ink);
        begin_layer(i, ctx, WHO, EXAMPLE)
    });
    // - .softend -   put the body's layer down through the mask.
    reg(interp, ctx, ".softend", |i, ctx| {
        let Some(soft) = ctx.borrow_mut().soft.pop() else {
            return fail(
                ctx,
                PsError::Rangecheck,
                "softclip ended without having begun",
            );
        };
        refuse_unclosed_inside(i, ctx, WHO)?;
        let Some(mut below) = ctx.borrow_mut().layers.pop() else {
            return fail(ctx, PsError::Rangecheck, "softclip's layer is missing");
        };
        let Some(mask) = soft.mask else {
            return fail(ctx, PsError::Rangecheck, "softclip's mask is missing");
        };
        let (w, h) = i.canvas_size();
        let (w, h) = (w as usize, h as usize);
        let ink = raster::ink_area(i.canvas_premultiplied_rgba8(), w, h).unwrap_or([0, 0, 0, 0]);
        // The body's page out of the interpreter to mask it, then back in
        // to be read while the page below takes it.
        let area;
        {
            let mut layer = i.swap_canvas(below).map_err(|_| PsError::Rangecheck)?;
            area = raster::mask_apply(
                layer.premultiplied_rgba8_mut(),
                w,
                &mask.alpha,
                mask.support,
                ink,
                soft.outside,
            );
            below = i.swap_canvas(layer).map_err(|_| PsError::Rangecheck)?;
        }
        raster::composite_area(
            below.premultiplied_rgba8_mut(),
            i.canvas_premultiplied_rgba8(),
            w,
            area,
            1.0,
            Blend::Normal,
        );
        let layer = i.swap_canvas(below).map_err(|_| PsError::Rangecheck)?;
        // The mask left the layer transparent outside `area`.
        put_spare(ctx, layer, area);
        ctx.borrow_mut().recycle_mask(mask);
        Ok(())
    });
}
