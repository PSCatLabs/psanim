//! `cachedlayer`: a procedure drawn once onto a layer of its own, kept as
//! pixels across frames and composited through the clip in force each time
//! it is asked for again (#171).
//!
//! A chalk film reveals a stroke by drawing the whole stroke every frame
//! under a clip that grows with the pen: the stroke's texture is built again
//! every frame for the sliver that shows. `key proc cachedlayer` draws `proc`
//! the first time a key is asked for, on a transparent layer with no clip,
//! keeps that layer's painted box here, and puts it down through the clip
//! with PSCat's `Interp::draw_page`. Later frames asking for the same key
//! only put the pixels down.
//!
//! **The cache is an optimisation, never state.** Both ways (the first
//! time, and every time after) end in the same put-down of the same pixels
//! onto the same canvas, so a frame comes out the same whether its keys were
//! drawn on this frame, on an earlier one, on another thread's copy of the
//! movie, or never kept at all (a budget of 0). What could break that is
//! guarded, not trusted:
//!
//! - The pixels are a function of the key: the caller's key, plus what the
//!   body inherits that a caller cannot be expected to spell (the CTM, the
//!   colour, alpha, blend mode and line width, the canvas size, and the
//!   component being drawn, with its seed and parameters).
//! - A body that reads the clock or the host's inputs (`reads.rs` counts
//!   every such read), or draws from `rand` (the seed `rrand` gives
//!   moved), is drawn and put down but not kept: its picture belongs to the
//!   moment, not to the key.
//! - The body runs inside `save` ... `restore`, so what it defines is
//!   forgotten and a hit (which runs nothing) leaves the interpreter as a
//!   miss does. It must leave the operand stack as it found it.
//! - The canvas is swapped out and back on a hit as on a miss: a swap drops
//!   PSCat's 16-bit fill shadow, and a later translucent fill rounds from
//!   whatever the shadow holds.
//! - `Movie::set_layer_cache_verify` draws the body on a hit too and fails
//!   if its pixels differ from the kept ones: a key that does not cover
//!   what the body draws is found, not shipped. `psanim check` turns it on.
//!
//! Memory is bounded per movie: [`DEFAULT_BUDGET`] bytes of pixels and keys,
//! least recently used first out, and an entry larger than the whole budget
//! is drawn but never kept. Each render thread loads its own movie, so a
//! render on n threads holds up to n budgets.

use std::collections::HashMap;
use std::rc::Rc;

use pscat::host::{Sampling, Value};
use pscat::{Interp, Page, PsError};

use crate::ops::{Shared, fail, reg};

/// Bytes of pixels and keys one movie keeps by default: 64 MiB, about
/// seventeen full 1280x720 layers, or hundreds of strokes cropped to their
/// box.
pub const DEFAULT_BUDGET: usize = 64 << 20;

/// The most entries kept, whatever their size.
const MAX_ENTRIES: usize = 4096;

/// The longest key kept, in bytes once serialised. A longer one is an
/// error: a key is a name for a picture, not the picture's data.
pub(crate) const MAX_KEY_BYTES: usize = 4096;

/// Kept pixels: the painted box of a layer, premultiplied, and where on the
/// canvas it goes. An empty box (nothing painted) has no page.
pub(crate) struct Raster {
    pub page: Option<Page>,
    /// The box's top-left corner on the canvas, in pixels, and its size.
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

impl Raster {
    fn bytes(&self) -> usize {
        self.w * self.h * 4
    }

    /// The same pixels as `other`, in the same place.
    pub fn same_as(&self, other: &Raster) -> bool {
        (self.x, self.y, self.w, self.h) == (other.x, other.y, other.w, other.h)
            && match (&self.page, &other.page) {
                (None, None) => true,
                (Some(a), Some(b)) => a.premultiplied_rgba8() == b.premultiplied_rgba8(),
                _ => false,
            }
    }
}

struct Entry {
    raster: std::rc::Rc<Raster>,
    used: u64,
}

/// One `cachedlayer` drawing its body: what `.cacheend` checks and keeps.
pub(crate) struct Drawing {
    pub key: Vec<u8>,
    /// The operand stack's height the body must leave.
    pub depth: usize,
    /// The count of clock and input reads when the body began.
    pub reads: u64,
    /// The hit regions tagged so far when the body began (`Ctx::hit_tags`).
    pub hit_tags: u64,
    /// `rrand` when the body began.
    pub seed: i64,
    /// The dictionary stack's height the body must leave.
    pub dicts: i64,
    /// The dictionaries on that stack when the body began, bottom first,
    /// as the procedure the prelude made of them: held as the objects they
    /// are, which a dictionary's own `Value` would copy and so lose which
    /// one it was.
    pub dict_stack: Option<Value>,
    /// Layers open once the body's own layer was: the body must close
    /// what it opens.
    pub layers: usize,
    /// The `save` the prelude took before the body, handed back for its
    /// `restore`. Held here, not on the operand stack, so the body sees
    /// its caller's operands on top.
    pub save: Option<Value>,
    /// Under verification: the kept raster the body's pixels must match.
    pub expect: Option<std::rc::Rc<Raster>>,
}

/// The rasters kept for one movie.
pub struct LayerCache {
    entries: HashMap<Vec<u8>, Entry>,
    bytes: usize,
    budget: usize,
    clock: u64,
    pub(crate) verify: bool,
    /// The key `.cachelook` just looked up, for the miss that follows.
    pub(crate) looked: Option<Vec<u8>>,
    /// Bodies being drawn, innermost last (a body may use `cachedlayer`).
    pub(crate) drawing: Vec<Drawing>,
    /// The raster the next `.cacheplace` puts down.
    pub(crate) place: Option<std::rc::Rc<Raster>>,
    hits: u64,
    misses: u64,
}

impl Default for LayerCache {
    fn default() -> Self {
        LayerCache {
            entries: HashMap::new(),
            bytes: 0,
            budget: DEFAULT_BUDGET,
            clock: 0,
            verify: false,
            looked: None,
            drawing: Vec::new(),
            place: None,
            hits: 0,
            misses: 0,
        }
    }
}

impl LayerCache {
    /// Change the budget, dropping the least recently used entries until
    /// what is kept fits. 0 keeps nothing.
    pub fn set_budget(&mut self, bytes: usize) {
        self.budget = bytes;
        self.evict_to(self.budget);
    }

    /// Bytes kept now (pixels and keys).
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Entries kept now.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Lookups that found their key, and those that drew the body.
    pub fn counts(&self) -> (u64, u64) {
        (self.hits, self.misses)
    }

    /// Forget the moment's bookkeeping (not the kept rasters): a frame is
    /// about to be drawn, and one that failed may have left a body open.
    pub(crate) fn begin_moment(&mut self) {
        self.looked = None;
        self.drawing.clear();
        self.place = None;
    }

    pub(crate) fn get(&mut self, key: &[u8]) -> Option<std::rc::Rc<Raster>> {
        self.clock += 1;
        let clock = self.clock;
        let e = self.entries.get_mut(key)?;
        e.used = clock;
        Some(e.raster.clone())
    }

    pub(crate) fn note(&mut self, hit: bool) {
        if hit {
            self.hits += 1;
        } else {
            self.misses += 1;
        }
    }

    /// Keep `raster` under `key` if it fits the budget.
    pub(crate) fn insert(&mut self, key: Vec<u8>, raster: std::rc::Rc<Raster>) {
        let size = raster.bytes() + key.len();
        if size > self.budget {
            return;
        }
        if let Some(old) = self.entries.remove(&key) {
            self.bytes -= old.raster.bytes() + key.len();
        }
        self.evict_to(self.budget - size);
        while self.entries.len() >= MAX_ENTRIES {
            self.evict_one();
        }
        self.clock += 1;
        self.bytes += size;
        self.entries.insert(
            key,
            Entry {
                raster,
                used: self.clock,
            },
        );
    }

    fn evict_to(&mut self, limit: usize) {
        while self.bytes > limit && !self.entries.is_empty() {
            self.evict_one();
        }
    }

    fn evict_one(&mut self) {
        let oldest = self
            .entries
            .iter()
            .min_by_key(|(_, e)| e.used)
            .map(|(k, _)| k.clone());
        if let Some(k) = oldest
            && let Some(e) = self.entries.remove(&k)
        {
            self.bytes -= e.raster.bytes() + k.len();
        }
    }
}

/// Append a plain value to a key, tagged so different shapes never meet.
/// `None` for a value with no plain form (a procedure, a dictionary, ...).
pub(crate) fn key_value(out: &mut Vec<u8>, v: &Value) -> Option<()> {
    match v {
        Value::Null => out.push(0),
        Value::Bool(b) => out.extend_from_slice(&[1, u8::from(*b)]),
        Value::Int(n) => {
            out.push(2);
            out.extend_from_slice(&n.to_le_bytes());
        }
        Value::Real(r) => {
            out.push(3);
            out.extend_from_slice(&r.to_bits().to_le_bytes());
        }
        Value::Name(s) => {
            out.push(4);
            out.extend_from_slice(&(s.len() as u64).to_le_bytes());
            out.extend_from_slice(s.as_bytes());
        }
        Value::String(s) => {
            out.push(5);
            out.extend_from_slice(&(s.len() as u64).to_le_bytes());
            out.extend_from_slice(s);
        }
        Value::Array(a) => {
            out.push(6);
            out.extend_from_slice(&(a.len() as u64).to_le_bytes());
            for x in a {
                key_value(out, x)?;
            }
        }
        _ => return None,
    }
    Some(())
}

/// Two 64-bit FNV-1a hashes of `bytes` from different bases.
fn hash128(bytes: &[u8]) -> [u8; 16] {
    let mut h = [0xcbf2_9ce4_8422_2325u64, 0x6c62_272e_07bb_0142u64];
    for b in bytes {
        for x in &mut h {
            *x = (*x ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3);
        }
    }
    let mut out = [0u8; 16];
    out[..8].copy_from_slice(&h[0].to_le_bytes());
    out[8..].copy_from_slice(&h[1].to_le_bytes());
    out
}

/// A canvas-sized layer's painted box, cropped out of its pixels.
pub(crate) fn crop(px: &[u8], w: usize, h: usize) -> Raster {
    let Some((x0, y0, x1, y1)) = crate::raster::painted_box(px, w, h) else {
        return Raster {
            page: None,
            x: 0,
            y: 0,
            w: 0,
            h: 0,
        };
    };
    let (cw, ch) = (x1 - x0, y1 - y0);
    let mut out = Vec::with_capacity(cw * ch * 4);
    for y in y0..y1 {
        out.extend_from_slice(&px[(y * w + x0) * 4..(y * w + x1) * 4]);
    }
    let page = Page::from_premultiplied_rgba8(cw as u32, ch as u32, out);
    Raster {
        page,
        x: x0,
        y: y0,
        w: cw,
        h: ch,
    }
}

const WHO: &str = "`cachedlayer`";
const EXAMPLE: &str = "`/key { << /Alpha 0.5 >> begingroup ... endgroup } cachedlayer`";

/// The whole key of a lookup: the caller's, then what the body inherits.
fn full_key(i: &mut Interp, ctx: &Shared) -> Result<Vec<u8>, PsError> {
    let width = i.pop_f64()?;
    let blend = i.pop_name()?;
    let alpha = i.pop_f64()?;
    let (b, g, r) = (i.pop_f64()?, i.pop_f64()?, i.pop_f64()?);
    let m = i.pop_numbers()?;
    let state = i.pop_value()?;
    let user = i.pop_value()?;
    let mut key = Vec::with_capacity(128);
    if key_value(&mut key, &user).is_none() || key.len() > MAX_KEY_BYTES {
        return fail(
            ctx,
            PsError::Typecheck,
            format!(
                "cachedlayer's key must be a number, name, string, boolean or an array of them, at most {MAX_KEY_BYTES} bytes: it names the picture, so a procedure or a dictionary cannot be one"
            ),
        );
    }
    key.push(0xff);
    // The inherited state (dash, caps, joins, flatness, the font with its
    // encoding, rand's seed, the instance) can be long: it goes in hashed,
    // 128 bits, where the caller's key goes in whole.
    let mut st = Vec::with_capacity(256);
    if key_value(&mut st, &state).is_none() {
        st.extend_from_slice(format!("{state:?}").as_bytes());
    }
    key.extend_from_slice(&hash128(&st));
    for x in m.iter().chain(&[r, g, b, alpha, width]) {
        key.extend_from_slice(&x.to_bits().to_le_bytes());
    }
    key.extend_from_slice(blend.as_bytes());
    let (cw, ch) = i.canvas_size();
    key.extend_from_slice(&cw.to_le_bytes());
    key.extend_from_slice(&ch.to_le_bytes());
    let c = ctx.borrow();
    key.extend_from_slice(&c.seed.to_le_bytes());
    // `span`, `cycle` and `dt` read these without reading the time.
    for x in c.scope_shape() {
        key.extend_from_slice(&x.to_bits().to_le_bytes());
    }
    // The viewport `width` and `height` report inside `within`.
    if let Some((vw, vh)) = c.views.last() {
        key.extend_from_slice(&vw.to_bits().to_le_bytes());
        key.extend_from_slice(&vh.to_bits().to_le_bytes());
    }
    for comp in &c.comps {
        key.push(0xfe);
        key.extend_from_slice(&comp.seed.to_le_bytes());
        key.extend_from_slice(&comp.scale.to_bits().to_le_bytes());
        key.extend_from_slice(&comp.dur.to_bits().to_le_bytes());
        for (name, v) in &comp.params {
            key.extend_from_slice(name.as_bytes());
            key.push(0);
            if key_value(&mut key, v).is_none() {
                key.extend_from_slice(format!("{v:?}").as_bytes());
            }
        }
    }
    Ok(key)
}

pub(crate) fn install(interp: &mut Interp, ctx: &Shared) {
    // key matrix r g b alpha /blend linewidth .cachelook bool: true when the
    // key's pixels are kept (`.cacheplace` puts them down), false when the
    // body must be drawn (`.cachebegin` ... `.cacheend`).
    reg(interp, ctx, ".cachelook", |i, ctx| {
        let key = full_key(i, ctx)?;
        crate::ops::refuse_in_group(i, ctx, WHO, EXAMPLE)?;
        let mut c = ctx.borrow_mut();
        let cache = &mut c.layer_cache;
        let kept = cache.get(&key);
        let hit = kept.is_some() && !cache.verify;
        cache.note(hit);
        if hit {
            cache.place = kept;
            drop(c);
            // A miss swaps the canvas out for the body's layer and back;
            // so does a hit, for the swap's side effect: it drops the fill
            // shadow, which decides how the next translucent fill rounds.
            let (w, h) = i.canvas_size();
            let (spare, dirty) = crate::ops::take_spare(ctx, w, h)?;
            let canvas = i.swap_canvas(spare).map_err(|_| PsError::Rangecheck)?;
            let spare = i.swap_canvas(canvas).map_err(|_| PsError::Rangecheck)?;
            crate::ops::put_spare(ctx, spare, dirty);
        } else {
            cache.looked = Some(key);
            // Under verification a kept key is drawn again and compared.
            cache.drawing.push(Drawing {
                key: Vec::new(),
                depth: 0,
                reads: 0,
                hit_tags: 0,
                seed: 0,
                dicts: 0,
                dict_stack: None,
                layers: 0,
                save: None,
                expect: kept,
            });
        }
        i.push_bool(hit);
        Ok(())
    });
    // proc save seed dicts snap .cachebegin proc: the body is about to run (the
    // procedure on top), on a fresh transparent layer.
    reg(interp, ctx, ".cachebegin", |i, ctx| {
        let dict_stack = i.pop_value()?;
        let dicts = i.pop_int()?;
        let seed = i.pop_int()?;
        let save = i.pop_value()?;
        {
            let mut c = ctx.borrow_mut();
            let reads = c.reads.seen();
            let hit_tags = c.hit_tags;
            let cache = &mut c.layer_cache;
            let (Some(key), Some(d)) = (cache.looked.take(), cache.drawing.last_mut()) else {
                drop(c);
                return fail(ctx, PsError::Rangecheck, ".cachebegin without .cachelook");
            };
            d.key = key;
            d.depth = i.operand_count().saturating_sub(1);
            d.reads = reads;
            d.hit_tags = hit_tags;
            d.seed = seed;
            d.dicts = dicts;
            d.dict_stack = Some(dict_stack);
            d.save = Some(save);
        }
        crate::ops::begin_layer(i, ctx, WHO, EXAMPLE)?;
        let mut c = ctx.borrow_mut();
        let open = c.layers.len();
        if let Some(d) = c.layer_cache.drawing.last_mut() {
            d.layers = open;
        }
        Ok(())
    });
    // - .cachesnap snap: the dictionaries the innermost body began with.
    reg(interp, ctx, ".cachesnap", |i, ctx| {
        let snap = ctx
            .borrow()
            .layer_cache
            .drawing
            .last()
            .and_then(|d| d.dict_stack.clone());
        match snap {
            Some(snap) => i.push_value(&snap),
            None => fail(ctx, PsError::Rangecheck, ".cachesnap without .cachebegin"),
        }
    });
    // seed dicts same .cacheend save seed0: the body is done; keep its layer if
    // it may be kept. Leaves the save for `restore` and the seed the body
    // began with for `srand`, so rand goes on as if the body had not run,
    // whether it ran or not.
    reg(interp, ctx, ".cacheend", |i, ctx| {
        let same = i.pop_bool()?;
        let dicts = i.pop_int()?;
        let seed = i.pop_int()?;
        // The body broke the contract: the drawing stays open, as a body
        // that failed does, for `.cacheabort` (#692) or the next frame.
        let Some(d) = ctx
            .borrow()
            .layer_cache
            .drawing
            .last()
            .map(|d| (d.layers, d.depth, d.dicts))
        else {
            return fail(ctx, PsError::Rangecheck, ".cacheend without .cachebegin");
        };
        let (layers, depth, dicts0) = d;
        crate::ops::refuse_unclosed_inside(i, ctx, WHO)?;
        if ctx.borrow().layers.len() != layers {
            return fail(
                ctx,
                PsError::Rangecheck,
                "cachedlayer's procedure left a layer open (a beginlayer without its endlayer): close every layer it opens inside it",
            );
        }
        let unbalanced = |what: &str, before: i64, after: i64| {
            format!(
                "cachedlayer's procedure must leave the {what} stack as it found it (it began with {before} and ended with {after}): a kept picture runs no procedure, so it could not do the same"
            )
        };
        if i.operand_count() != depth {
            let msg = unbalanced("operand", depth as i64, i.operand_count() as i64);
            return fail(ctx, PsError::Rangecheck, msg);
        }
        if dicts != dicts0 {
            let msg = unbalanced("dictionary", dicts0, dicts);
            return fail(ctx, PsError::Rangecheck, msg);
        }
        if !same {
            return fail(
                ctx,
                PsError::Rangecheck,
                "cachedlayer's procedure must leave the same dictionaries on the dictionary stack as it found (it ended with as many, but not the same ones): a kept picture runs no procedure, so it could not do the same",
            );
        }
        let Some(d) = ctx.borrow_mut().layer_cache.drawing.pop() else {
            return fail(ctx, PsError::Rangecheck, ".cacheend without .cachebegin");
        };
        let Some(below) = ctx.borrow_mut().layers.pop() else {
            return fail(ctx, PsError::Rangecheck, ".cacheend without its layer");
        };
        let layer = i.swap_canvas(below).map_err(|_| PsError::Rangecheck)?;
        let (w, h) = (layer.width() as usize, layer.height() as usize);
        let raster = Rc::new(crop(layer.premultiplied_rgba8(), w, h));
        let dirty = [raster.x, raster.y, raster.x + raster.w, raster.y + raster.h];
        crate::ops::put_spare(ctx, layer, dirty);
        let mut c = ctx.borrow_mut();
        // A body that tagged a hit region is not kept either: a kept
        // picture runs nothing, so a later frame would have no region (#78).
        let pure = seed == d.seed && c.reads.seen() == d.reads && c.hit_tags == d.hit_tags;
        if let Some(expect) = &d.expect
            && pure
            && !expect.same_as(&raster)
        {
            drop(c);
            return fail(
                ctx,
                PsError::Rangecheck,
                "cachedlayer's procedure drew a different picture under a key it drew before: the key must name everything the procedure draws from (the stroke, its seed and options); the graphics state and the component instance are added for you",
            );
        }
        if pure {
            c.layer_cache.insert(d.key, raster.clone());
        }
        c.layer_cache.place = Some(raster);
        drop(c);
        if let Some(save) = &d.save {
            i.push_value(save)?;
        }
        i.push_int(d.seed);
        Ok(())
    });
    // n .cacheabort save|null seed true | false: a body failed inside a
    // `stopped` (#692): forget the drawings begun past n, keeping nothing,
    // and hand back the save and the seed the outermost of them began with,
    // for `srand` and `restore` as `.cacheend` would; false when none was
    // begun. Its layer is `.motionunwind`'s to drop.
    reg(interp, ctx, ".cacheabort", |i, ctx| {
        let n = i.pop_int()?.max(0) as usize;
        let mut c = ctx.borrow_mut();
        let cache = &mut c.layer_cache;
        cache.looked = None;
        if cache.drawing.len() <= n {
            drop(c);
            i.push_bool(false);
            return Ok(());
        }
        let first = cache.drawing.drain(n..).next();
        drop(c);
        let Some(d) = first else {
            i.push_bool(false);
            return Ok(());
        };
        i.push_value(d.save.as_ref().unwrap_or(&Value::Null))?;
        i.push_int(d.seed);
        i.push_bool(true);
        Ok(())
    });
    // .cacherect matrix true | false: where the raster to put down goes, as
    // a CTM mapping the unit square onto its box (device space, rows down).
    reg(interp, ctx, ".cacherect", |i, ctx| {
        let c = ctx.borrow();
        match c.layer_cache.place.as_deref() {
            Some(Raster {
                page: Some(_),
                x,
                y,
                w,
                h,
            }) => {
                let (x, y, w, h) = (*x as f64, *y as f64, *w as f64, *h as f64);
                drop(c);
                i.push_numbers(&[w, 0.0, 0.0, -h, x, y + h]);
                i.push_bool(true);
            }
            _ => i.push_bool(false),
        }
        Ok(())
    });
    // .cachedraw -: put the raster down through the CTM, clip, alpha and
    // blend mode in force (the prelude sets them).
    reg(interp, ctx, ".cachedraw", |i, ctx| {
        let place = ctx.borrow_mut().layer_cache.place.take();
        if let Some(Raster { page: Some(p), .. }) = place.as_deref() {
            i.draw_page(p, Sampling::Nearest)?;
        }
        Ok(())
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raster(w: usize, h: usize) -> std::rc::Rc<Raster> {
        std::rc::Rc::new(Raster {
            page: Page::from_premultiplied_rgba8(w as u32, h as u32, vec![255; w * h * 4]),
            x: 0,
            y: 0,
            w,
            h,
        })
    }

    #[test]
    fn the_budget_bounds_what_is_kept_oldest_out_first() {
        let mut c = LayerCache::default();
        c.set_budget(1000);
        c.insert(b"a".to_vec(), raster(10, 10)); // 401 bytes
        c.insert(b"b".to_vec(), raster(10, 10));
        assert_eq!(c.len(), 2);
        assert!(c.get(b"a").is_some()); // a is now the newer
        c.insert(b"c".to_vec(), raster(10, 10));
        assert!(c.bytes() <= 1000);
        assert!(c.get(b"b").is_none(), "the least recently used goes first");
        assert!(c.get(b"a").is_some() && c.get(b"c").is_some());
        // Larger than the whole budget: drawn, never kept, nothing evicted.
        c.insert(b"d".to_vec(), raster(20, 20));
        assert!(c.get(b"d").is_none());
        assert_eq!(c.len(), 2);
        c.set_budget(0);
        assert_eq!((c.len(), c.bytes()), (0, 0));
    }

    #[test]
    fn keys_of_different_shapes_differ() {
        let k = |v: Value| {
            let mut o = Vec::new();
            key_value(&mut o, &v).map(|_| o)
        };
        assert_ne!(k(Value::Int(1)), k(Value::Real(1.0)));
        assert_ne!(k(Value::Name("a".into())), k(Value::String(b"a".to_vec())));
        assert_ne!(
            k(Value::Array(vec![Value::Int(1), Value::Int(2)])),
            k(Value::Array(vec![
                Value::Array(vec![Value::Int(1)]),
                Value::Int(2)
            ]))
        );
        assert!(k(Value::Dict(vec![])).is_none());
    }
}
