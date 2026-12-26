//! psanim for the browser.
//!
//! A plain C ABI over [`psanim::Movie`], with no JavaScript glue generator:
//! the page instantiates the `.wasm` file directly and calls these exports
//! (see `web/psanim.js`). One movie is loaded at a time.
//!
//! Strings cross the boundary as UTF-8 in the module's memory: the page
//! writes into a buffer from [`pa_alloc`], and reads results through a
//! `*_ptr` / `*_len` pair. Pixels come back as straight (not
//! premultiplied) RGBA, which is what a canvas `ImageData` holds.
//!
//! The engine here is the same code as the native one. What the browser
//! build does not have is wall-clock limits (there is no clock in
//! `wasm32-unknown-unknown`; step limits work), threads, and file access:
//! a program can read PSCat's built-in libraries and nothing else.

use std::cell::RefCell;

use std::collections::BTreeMap;

use psanim::{Budget, Limits, Mode, Movie, Options, Param, Scale, Signals};

mod readable;

#[derive(Default)]
struct State {
    movie: Option<Movie>,
    pixels: Vec<u8>,
    size: (u32, u32),
    /// The last error, or the last successful result, as JSON.
    error: String,
    meta: String,
    text: String,
    /// Parameters for the next [`pa_load`], from [`pa_param`].
    params: BTreeMap<String, Param>,
    /// Signals for the next [`pa_load`], from [`pa_load_signals`].
    signals: Option<Signals>,
    /// The result of [`pa_catalog`] or [`pa_catalog_names`].
    out: String,
    /// The sounds the last frame drawn made, as a JSON array; empty for
    /// none (see [`pa_sounds_ptr`]).
    sounds: String,
    /// The samples of the last [`pa_voice`].
    voice: Vec<f32>,
    /// The last [`pa_render`] drew (its text is the frame's, for
    /// [`pa_frame_text`]).
    drawn: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

/// Read a string the page wrote into memory from [`pa_alloc`].
///
/// # Safety
/// `ptr` must point to `len` readable bytes.
unsafe fn text<'a>(ptr: *const u8, len: usize) -> &'a str {
    if ptr.is_null() || len == 0 {
        return "";
    }
    // SAFETY: the caller's contract.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    std::str::from_utf8(bytes).unwrap_or("")
}

/// Allocate `len` bytes for the page to write a string into.
#[unsafe(no_mangle)]
pub extern "C" fn pa_alloc(len: usize) -> *mut u8 {
    let mut buf = Vec::<u8>::with_capacity(len.max(1));
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr
}

/// Free a buffer from [`pa_alloc`].
///
/// # Safety
/// `ptr` must come from `pa_alloc(len)` and not have been freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pa_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        // SAFETY: the caller's contract: same pointer and capacity.
        drop(unsafe { Vec::from_raw_parts(ptr, 0, len.max(1)) });
    }
}

/// Give the next [`pa_load`] a value for the program's `/name default
/// param`: a number if it parses as one, else text (never a literal: a
/// page's `"[SALE]"` stays text). The values apply to one load and are
/// then cleared.
///
/// # Safety
/// `name` and `value` must point to `nlen` and `vlen` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pa_param(name: *const u8, nlen: usize, value: *const u8, vlen: usize) {
    // SAFETY: the caller's contract.
    let (name, value) = unsafe { (text(name, nlen), text(value, vlen)) };
    with(|s| {
        s.params.insert(name.to_string(), Param::parse(value));
    });
}

/// Give the next [`pa_load`] a value for the program's `/name default
/// param` as JSON: an array is an array, an object a dictionary with name
/// keys, a string text, an integer an integer. Nothing in it is run.
/// Returns 0, or 1 with the error in [`pa_error_ptr`]; a failure also drops
/// the values given so far, so a page that stops opening does not leave
/// them for the next load.
///
/// # Safety
/// `name` and `value` must point to `nlen` and `vlen` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pa_param_json(
    name: *const u8,
    nlen: usize,
    value: *const u8,
    vlen: usize,
) -> i32 {
    // SAFETY: the caller's contract.
    let (name, value) = unsafe { (text(name, nlen), text(value, vlen)) };
    with(|s| match Param::from_json(value) {
        Ok(p) => {
            s.params.insert(name.to_string(), p);
            0
        }
        Err(e) => {
            s.params.clear();
            s.signals = None;
            let e = psanim::Error::new(
                psanim::Phase::Load,
                "param",
                format!("parameter {name}: {e}"),
            );
            s.error = e.to_json().to_string();
            s.text = e.to_string();
            1
        }
    })
}

/// Give the next [`pa_load`] the signals and events of a signals CSV
/// (what `psanim render --signals` reads, and `psanim analyze` (#192) writes: a
/// `t` column, then a column per signal, `name!` an event track, `name$` a
/// text track), read at movie time by `signal`, `sinceevent` and the
/// rest, in setup too. They apply to one load and are then cleared, as the
/// parameters are; a second call before the load replaces the first.
/// Signals the page sets later ([`pa_set_signal`]) take a name's place.
/// Returns 0, or 1 with the error in [`pa_error_ptr`] (kind `signals`);
/// a failure also drops the parameters and signals given so far.
///
/// # Safety
/// `csv` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pa_load_signals(csv: *const u8, len: usize) -> i32 {
    // SAFETY: the caller's contract.
    let csv = unsafe { text(csv, len) };
    with(|s| match Signals::from_csv(csv) {
        Ok(signals) => {
            s.signals = Some(signals);
            0
        }
        Err(e) => {
            s.params.clear();
            s.signals = None;
            let e = psanim::Error::new(psanim::Phase::Load, "signals", format!("signals: {e}"));
            s.error = e.to_json().to_string();
            s.text = e.to_string();
            1
        }
    })
}

/// Put the source of the catalog entry `name` where [`pa_out_ptr`] reads
/// it. Returns its length, or -1 when there is no such entry. A catalog
/// entry is a whole movie: load it with [`pa_load`], with parameters from
/// [`pa_param`].
///
/// # Safety
/// `name` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pa_catalog(name: *const u8, len: usize) -> i32 {
    // SAFETY: the caller's contract.
    let name = unsafe { text(name, len) };
    with(|s| match psanim::catalog::source(name) {
        Some(src) => {
            s.out = src.to_string();
            src.len() as i32
        }
        None => {
            s.out.clear();
            -1
        }
    })
}

/// Put the catalog's entry names, one per line, where [`pa_out_ptr`]
/// reads them. Returns the length.
#[unsafe(no_mangle)]
pub extern "C" fn pa_catalog_names() -> i32 {
    with(|s| {
        s.out = psanim::CATALOG
            .iter()
            .map(|e| e.0)
            .collect::<Vec<_>>()
            .join("\n");
        s.out.len() as i32
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn pa_out_ptr() -> *const u8 {
    with(|s| s.out.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn pa_out_len() -> usize {
    with(|s| s.out.len())
}

/// Load a program. `scale` is pixels per canvas unit (0 for 1.0);
/// `max_steps` caps the interpreter steps of setup and of each frame (0 for
/// no cap). Returns 0 on success; on failure [`pa_error_ptr`] has the
/// error as JSON.
///
/// # Safety
/// `src` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pa_load(src: *const u8, len: usize, scale: f64, max_steps: f64) -> i32 {
    // SAFETY: the caller's contract.
    let source = unsafe { text(src, len) };
    let limits = if max_steps >= 1.0 {
        Limits::none().with_max_steps(max_steps as u64)
    } else {
        Limits::none()
    };
    let (params, signals) = with(|s| (std::mem::take(&mut s.params), s.signals.take()));
    let options = Options {
        params,
        signals: signals.unwrap_or_default(),
        scale: Scale::Factor(if scale > 0.0 { scale } else { 1.0 }),
        budget: Budget {
            setup: limits,
            frame: limits,
        },
        // No disk in a browser: only the built-in libraries.
        read_roots: Some(Vec::new()),
        ..Options::default()
    };
    with(|s| {
        s.movie = None;
        s.sounds.clear();
        s.drawn = false;
        match Movie::load(source, &options) {
            Ok(mut movie) => {
                // For pa_frame_text: it costs nothing measurable and changes
                // no pixels.
                movie.set_text_check(true);
                s.meta = movie.meta().to_json().to_string();
                s.error.clear();
                s.movie = Some(movie);
                0
            }
            Err(e) => {
                s.error = e.to_json().to_string();
                s.text = e.to_string();
                1
            }
        }
    })
}

/// Render the moment `time` seconds in. Returns 0 on success, after which
/// [`pa_pixels_ptr`] holds `pa_width() * pa_height() * 4` bytes of straight
/// RGBA.
#[unsafe(no_mangle)]
pub extern "C" fn pa_render(time: f64) -> i32 {
    with(|s| {
        s.sounds.clear();
        s.drawn = false;
        let Some(movie) = s.movie.as_mut() else {
            s.error = r#"{"phase":"load","kind":"nomovie","message":"no movie is loaded"}"#.into();
            s.text = "no movie is loaded".into();
            return 1;
        };
        match movie.render_at(time) {
            Ok(frame) => {
                s.size = (frame.width, frame.height);
                s.pixels = frame.to_rgba8();
                s.error.clear();
                s.drawn = true;
                // A failed frame leaves its ticks' sounds in the movie, for
                // the next frame that draws.
                let sounds = movie.take_sounds();
                if !sounds.list.is_empty() {
                    s.sounds = sounds.list_json();
                }
                0
            }
            Err(e) => {
                s.error = e.to_json().to_string();
                s.text = e.to_string();
                1
            }
        }
    })
}

/// 1 when rendering the moment `time` now, with the signals and events as
/// they are, would draw exactly the picture of the last [`pa_render`]
/// (whose pixels the page still has), so the page can skip it; 0 when it
/// would not, or the engine cannot tell (no movie, the last render failed).
/// It runs no PostScript. See `psanim::Movie::unchanged_at`.
#[unsafe(no_mangle)]
pub extern "C" fn pa_unchanged(time: f64) -> i32 {
    with(|s| {
        s.movie
            .as_ref()
            .is_some_and(|m| m.unchanged_at(time))
            .into()
    })
}

/// Put the names of the hit regions of the last frame drawn that hold the
/// point (`x`, `y`) where [`pa_out_ptr`] reads them, as a JSON array of
/// strings, topmost first: `["ok"]`. The point is in canvas units, y up
/// (the `mousex` and `mousey` signals' space). `[]` for none, with no
/// movie, and after a failed render. Returns the length. It runs no
/// PostScript. See `psanim::Movie::hits_at`.
#[unsafe(no_mangle)]
pub extern "C" fn pa_hits(x: f64, y: f64) -> i32 {
    with(|s| {
        let names = s
            .movie
            .as_ref()
            .map(|m| m.hits_at(x, y))
            .unwrap_or_default();
        s.out = serde_json::to_string(&names).unwrap_or_else(|_| "[]".to_string());
        s.out.len() as i32
    })
}

/// Drop the loaded movie and free its memory.
#[unsafe(no_mangle)]
pub extern "C" fn pa_unload() {
    with(|s| {
        s.movie = None;
        s.pixels = Vec::new();
        s.sounds.clear();
        s.drawn = false;
    });
}

/// Put the words the last frame drawn shows where [`pa_out_ptr`] reads
/// them, for a screen reader: its strings in drawing order, one space
/// apart, at most 1024 bytes of UTF-8. Returns the length. Empty when it
/// drew no text, when what it drew is characters used as graphics (a
/// split-flap board, an odometer's wheels: overprinted, or more than 160
/// strings), for a persistent movie (its canvas keeps text that earlier
/// frames drew, which the frame's record does not have), with no movie,
/// before the first render and after a failed one. Text a `cachedlayer`
/// put down from its keep is not in it. It runs no PostScript.
#[unsafe(no_mangle)]
pub extern "C" fn pa_frame_text() -> i32 {
    with(|s| {
        s.out = match s.movie.as_ref() {
            Some(m) if s.drawn && m.meta().mode != Mode::Persistent => readable::readable(
                &m.frame_text(),
                f64::from(m.meta().width),
                f64::from(m.meta().height),
            ),
            _ => String::new(),
        };
        s.out.len() as i32
    })
}

/// Set the signal `name` for the frames rendered from now on: the page
/// calls this with the pointer position before each frame.
///
/// # Safety
/// `name` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pa_set_signal(name: *const u8, len: usize, value: f64) {
    // SAFETY: the caller's contract.
    let name = unsafe { text(name, len) };
    with(|s| {
        if let Some(m) = s.movie.as_mut() {
            m.set_signal(name, value);
        }
    });
}

/// Set the text signal `name` to the UTF-8 `text` (cut to 256 bytes at a
/// character's boundary), read by the program with
/// `/name (default) textsignal`, as data, for the frames rendered from now
/// on.
///
/// # Safety
/// `name` must point to `len` readable bytes, `text` to `text_len`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pa_set_text(
    name: *const u8,
    len: usize,
    text_ptr: *const u8,
    text_len: usize,
) {
    // SAFETY: the caller's contract.
    let (name, value) = unsafe { (text(name, len), text(text_ptr, text_len)) };
    with(|s| {
        if let Some(m) = s.movie.as_mut() {
            m.set_text(name, Some(value));
        }
    });
}

/// Forget the text signal `name`: `textsignal` gives its default again.
///
/// # Safety
/// `name` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pa_clear_text(name: *const u8, len: usize) {
    // SAFETY: the caller's contract.
    let name = unsafe { text(name, len) };
    with(|s| {
        if let Some(m) = s.movie.as_mut() {
            m.set_text(name, None);
        }
    });
}

/// Add an event at movie time `time` to the track `name`, for the
/// program's `sinceevent` and `eventcount`: a click, a key.
///
/// # Safety
/// `name` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pa_event(name: *const u8, len: usize, time: f64) {
    // SAFETY: the caller's contract.
    let name = unsafe { text(name, len) };
    with(|s| {
        if let Some(m) = s.movie.as_mut() {
            m.push_event(name, time);
        }
    });
}

/// Forget the events of the track `name` (a looping host's clock wrapped).
///
/// # Safety
/// `name` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pa_clear_events(name: *const u8, len: usize) {
    // SAFETY: the caller's contract.
    let name = unsafe { text(name, len) };
    with(|s| {
        if let Some(m) = s.movie.as_mut() {
            m.clear_events(name);
        }
    });
}

/// Add a reading of signal `name` taken at movie time `t`, keeping the
/// earlier ones, so the movie can read its recent past (`signalago`,
/// `signalseries`): what a live dashboard calls with each new value.
///
/// # Safety
/// `name` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pa_record_signal(name: *const u8, len: usize, t: f64, value: f64) {
    // SAFETY: the caller's contract.
    let name = unsafe { text(name, len) };
    with(|s| {
        if let Some(m) = s.movie.as_mut() {
            m.record_signal(name, t, value);
        }
    });
}

/// The most members one bank call sets: what `signalbank` reads at most.
const MAX_BANK: usize = 1024;

/// `n` doubles from `values`, which need not be aligned (the page writes
/// them into a [`pa_alloc`] buffer as bytes); `None` past [`MAX_BANK`].
///
/// # Safety
/// `values` must point to `n * 8` readable bytes.
unsafe fn doubles(values: *const u8, n: usize) -> Option<Vec<f64>> {
    if n > MAX_BANK {
        return None;
    }
    if n == 0 {
        return Some(Vec::new());
    }
    // SAFETY: the caller's contract: `n * 8` readable bytes.
    let bytes = unsafe { std::slice::from_raw_parts(values, n * 8) };
    Some(
        bytes
            .as_chunks::<8>()
            .0
            .iter()
            .map(|b| f64::from_le_bytes(*b))
            .collect(),
    )
}

/// Set a bank of signals in one call: value `k` becomes the signal
/// `prefix.k`, read by the program with `/prefix n signalbank` (the audio
/// bands are the bank `audio.band`). `values` holds `n` little-endian
/// doubles, at any alignment; `n` is at most 1024 (more sets nothing).
///
/// # Safety
/// `name` must point to `len` readable bytes and `values` to `n * 8`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pa_set_signal_bank(
    name: *const u8,
    len: usize,
    values: *const u8,
    n: usize,
) {
    // SAFETY: the caller's contract.
    let (name, values) = unsafe { (text(name, len), doubles(values, n)) };
    let Some(values) = values else { return };
    with(|s| {
        if let Some(m) = s.movie.as_mut() {
            m.set_signal_bank(name, &values);
        }
    });
}

/// Record a reading of a bank of signals taken at movie time `t`, keeping
/// the earlier ones (as [`pa_record_signal`] does for each member, up to a
/// million samples for the bank). The values are as for
/// [`pa_set_signal_bank`].
///
/// # Safety
/// `name` must point to `len` readable bytes and `values` to `n * 8`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pa_record_signal_bank(
    name: *const u8,
    len: usize,
    t: f64,
    values: *const u8,
    n: usize,
) {
    // SAFETY: the caller's contract.
    let (name, values) = unsafe { (text(name, len), doubles(values, n)) };
    let Some(values) = values else { return };
    with(|s| {
        if let Some(m) = s.movie.as_mut() {
            m.record_signal_bank(name, t, &values);
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn pa_pixels_ptr() -> *const u8 {
    with(|s| s.pixels.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn pa_width() -> u32 {
    with(|s| s.size.0)
}

#[unsafe(no_mangle)]
pub extern "C" fn pa_height() -> u32 {
    with(|s| s.size.1)
}

/// The loaded movie's metadata as JSON (`psanim info --json`'s `movie`).
#[unsafe(no_mangle)]
pub extern "C" fn pa_meta_ptr() -> *const u8 {
    with(|s| s.meta.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn pa_meta_len() -> usize {
    with(|s| s.meta.len())
}

/// The last error as JSON; empty after a success.
#[unsafe(no_mangle)]
pub extern "C" fn pa_error_ptr() -> *const u8 {
    with(|s| s.error.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn pa_error_len() -> usize {
    with(|s| s.error.len())
}

/// The last error as the text the command-line tool prints.
#[unsafe(no_mangle)]
pub extern "C" fn pa_error_text_ptr() -> *const u8 {
    with(|s| s.text.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn pa_error_text_len() -> usize {
    with(|s| s.text.len())
}

/// Put what the program has printed (`print`, `=`, `==`, `pstack`) since
/// the last call where [`pa_out_ptr`] reads it, and forget it here: after
/// a [`pa_load`], what the code before `animation` and the setup printed;
/// after a [`pa_render`], what that frame printed. Returns the length (0
/// when nothing was printed or no movie is loaded). The movie keeps 64 KB
/// between calls; past that the text ends with a line saying it was cut.
/// A failed load or frame puts what it printed in its error's `printed`;
/// after a failed frame the movie still holds that text, so the next call
/// here returns it again (a page that showed the error takes it first).
#[unsafe(no_mangle)]
pub extern "C" fn pa_take_printed() -> i32 {
    with(|s| {
        s.out = s
            .movie
            .as_mut()
            .map(|m| m.take_printed().text)
            .unwrap_or_default();
        s.out.len() as i32
    })
}

/// The sounds the last [`pa_render`] that drew made (`sound` in a
/// simulation's `step` or a persistent movie's scene), oldest first, as a
/// JSON array: `[{"t":0.5,"name":"thud","opts":{"Gain":0.5},"catchup":false}]`
/// (`psanim::Movie::take_sounds`). Empty (length 0) when it made none, and
/// after a failed render, a load or an unload: a failed frame leaves its
/// ticks' sounds for the next frame that draws. Valid until the next
/// render, load or unload.
#[unsafe(no_mangle)]
pub extern "C" fn pa_sounds_ptr() -> *const u8 {
    with(|s| s.sounds.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn pa_sounds_len() -> usize {
    with(|s| s.sounds.len())
}

/// Interpreter steps the last frame took (when a step cap is set).
#[unsafe(no_mangle)]
pub extern "C" fn pa_last_steps() -> f64 {
    with(|s| {
        s.movie
            .as_ref()
            .map_or(0.0, |m| m.last_frame_steps() as f64)
    })
}

/// The samples of the built-in voice `name` (`psanim::voice::render`) at
/// `rate` samples a second, with options as a JSON object (or nothing):
/// returns the sample count and leaves the samples (`f32`, mono) where
/// [`pa_voice_ptr`] reads them, until the next `pa_voice`. On an error (an
/// unknown name, a bad option or rate) returns -1 and puts the reason where
/// [`pa_out_ptr`] reads it. Needs no movie and does not touch one.
///
/// # Safety
/// `name` and `opts` must point to `nlen` and `olen` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pa_voice(
    name: *const u8,
    nlen: usize,
    opts: *const u8,
    olen: usize,
    rate: u32,
) -> i32 {
    // SAFETY: the caller's contract.
    let (name, opts) = unsafe { (text(name, nlen), text(opts, olen)) };
    with(|s| match psanim::voice::render_json(name, opts, rate) {
        Ok(samples) => {
            s.voice = samples;
            s.voice.len() as i32
        }
        Err(e) => {
            s.voice = Vec::new();
            s.out = e.message;
            -1
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn pa_voice_ptr() -> *const f32 {
    with(|s| s.voice.as_ptr())
}

/// Put the built-in voices' names, one per line, where [`pa_out_ptr`]
/// reads them. Returns the length.
#[unsafe(no_mangle)]
pub extern "C" fn pa_voice_names() -> i32 {
    with(|s| {
        s.out = psanim::voice::names().collect::<Vec<_>>().join("\n");
        s.out.len() as i32
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn string(ptr: *const u8, len: usize) -> String {
        // SAFETY: the exports return pointers into live state.
        String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(ptr, len) }).into_owned()
    }

    #[test]
    fn a_voice_is_the_engines_samples() {
        let (name, opts) = ("chime", r#"{"Pitch":660}"#);
        // SAFETY: live strings.
        let n = unsafe { pa_voice(name.as_ptr(), name.len(), opts.as_ptr(), opts.len(), 44100) };
        assert!(n > 0);
        // SAFETY: `n` samples at the pointer.
        let got = unsafe { std::slice::from_raw_parts(pa_voice_ptr(), n as usize) };
        assert_eq!(
            got,
            &psanim::voice::render_json(name, opts, 44100).unwrap()[..]
        );
        // SAFETY: live strings; no options.
        assert_eq!(
            unsafe { pa_voice(name.as_ptr(), name.len(), opts.as_ptr(), 0, 1) },
            -1
        );
        assert!(string(pa_out_ptr(), pa_out_len()).contains("sample rate"));
        let n = pa_voice_names();
        assert!(string(pa_out_ptr(), n as usize).starts_with("click\ntick\n"));
    }

    /// A signals CSV (`psanim analyze`'s format) reaches the next load at
    /// movie time, setup included, and that load only.
    #[test]
    fn signals_from_csv_reach_the_next_load() {
        let red = || {
            // SAFETY: a 4x4 frame's pixels.
            unsafe { std::slice::from_raw_parts(pa_pixels_ptr(), 4)[0] }
        };
        let load = |src: &str| {
            // SAFETY: a live string.
            unsafe { pa_load(src.as_ptr(), src.len(), 1.0, 1e6) }
        };
        let csv = "t,audio.level,audio.beat!\n0,0,\n1,1,x\n2,0.5,\n";
        // SAFETY: a live string.
        assert_eq!(unsafe { pa_load_signals(csv.as_ptr(), csv.len()) }, 0);
        // Setup reads the level at 0 (none: -1 when missing); frames read it
        // at their time, and the beat at 1 s.
        let src = "/audio.level hassignal { 0 } { 1 } ifelse /missing exch def
                   << /Size [4 4] /Duration 2 >> animation
                   /scene { /audio.level signal missing add
                            /audio.beat eventcount 0 setrgbcolor 0 0 4 4 rectfill } def";
        assert_eq!(load(src), 0);
        assert_eq!(pa_render(0.5), 0);
        assert!((127..=128).contains(&red()), "{}", red());
        assert_eq!(pa_render(1.5), 0);
        assert_eq!(red(), 191, "interpolated between 1 and 0.5");
        // SAFETY: a 4x4 frame's pixels.
        assert_eq!(unsafe { *pa_pixels_ptr().add(1) }, 255, "the beat at 1 s");
        // One load only: the next has none (and setup sees none).
        assert_eq!(load(src), 0);
        assert_eq!(pa_render(0.5), 0);
        assert_eq!(red(), 255, "no signal: 0 plus the setup's 1");
        // An event column with no marked cell is the same as no column, for
        // pkaudio's beats too, which are then its own (#827): four hits.
        let src = "<< /Size [4 4] /Duration 3 >> animation /pkaudio use
                   /scene { audiobeats 20 mul 255 div /audio.onset eventcount 20 mul 255 div
                            /audio.beat eventcount 20 mul 255 div setrgbcolor
                            0 0 4 4 rectfill } def";
        let drawn = |tracks: &str, cells: [&str; 2]| {
            let mut csv = format!("t,audio.level{tracks}\n0,0{}\n", cells[1]);
            for k in 0..20 {
                let (t, level) = (0.5 + f64::from(k) * 0.1, 0.9 - 0.15 * f64::from(k % 5));
                csv += &format!("{t:.1},{level}{}\n", cells[usize::from(k % 5 != 0)]);
            }
            // SAFETY: a live string.
            assert_eq!(unsafe { pa_load_signals(csv.as_ptr(), csv.len()) }, 0);
            assert_eq!(load(src), 0);
            assert_eq!(pa_render(2.9), 0);
            // SAFETY: a 4x4 frame's pixels.
            unsafe { std::slice::from_raw_parts(pa_pixels_ptr(), 3) }.to_vec()
        };
        assert_eq!(drawn(",audio.onset!", [",x", ","]), [80, 80, 0]);
        let empty = drawn(",audio.onset!,audio.beat!", [",x,", ",,"]);
        assert_eq!(empty, [80, 80, 0], "its own beats");
        let given = drawn(",audio.onset!,audio.beat!", [",x,x", ",,"]);
        assert_eq!(given, [80, 80, 80], "the file's");
        assert_eq!(drawn("", ["", ""]), [0, 0, 0], "no onsets, no accents");
        assert_eq!(drawn(",audio.onset!", [",", ","]), [0, 0, 0]);
        // A CSV that does not read is an error, and drops the parameters
        // given so far as well.
        let (k, v) = ("Level", "0.5");
        // SAFETY: live strings.
        unsafe { pa_param(k.as_ptr(), k.len(), v.as_ptr(), v.len()) };
        let bad = "t,level\n0,loud\n";
        // SAFETY: a live string.
        assert_eq!(unsafe { pa_load_signals(bad.as_ptr(), bad.len()) }, 1);
        let err = string(pa_error_ptr(), pa_error_len());
        assert!(
            err.contains("\"kind\":\"signals\"") && err.contains("loud"),
            "{err}"
        );
        assert!(with(|s| s.params.is_empty() && s.signals.is_none()));
        pa_unload();
    }

    /// The words the last frame drew, for a screen reader.
    #[test]
    fn frame_text_is_the_last_frames_words() {
        let words = || {
            let n = pa_frame_text();
            string(pa_out_ptr(), n as usize)
        };
        assert_eq!(words(), "", "no movie");
        let src = "<< /Size [200 100] /Duration 2 /FPS 10 >> animation
                   /scene { /Helvetica findfont unicodefont 20 scalefont setfont
                            10 60 moveto (Grüße) show
                            now 1 ge { 10 20 moveto (from 1 s) show } if
                            now 1.5 ge { nosuchword } if } def";
        // SAFETY: `src` is a live string.
        assert_eq!(unsafe { pa_load(src.as_ptr(), src.len(), 0.5, 1e6) }, 0);
        assert_eq!(words(), "", "nothing drawn yet");
        assert_eq!(pa_render(0.0), 0);
        assert_eq!(words(), "Grüße");
        assert_eq!(pa_render(1.2), 0);
        assert_eq!(words(), "Grüße from 1 s");
        assert_eq!(pa_render(1.6), 1);
        assert_eq!(words(), "", "a failed frame");
        // A persistent movie's canvas keeps what earlier frames drew.
        let kept = "<< /Size [200 100] /Persist true >> animation
                    /scene { /Helvetica 20 selectfont 10 60 moveto (kept) show } def";
        // SAFETY: `kept` is a live string.
        assert_eq!(unsafe { pa_load(kept.as_ptr(), kept.len(), 0.5, 1e6) }, 0);
        assert_eq!(pa_render(0.5), 0);
        assert_eq!(words(), "");
        pa_unload();
        assert_eq!(words(), "", "unloaded");
    }

    /// A click asks which named regions of the last frame hold it.
    #[test]
    fn hits_name_the_regions_of_the_last_frame() {
        let hits = |x: f64, y: f64| {
            let n = pa_hits(x, y);
            string(pa_out_ptr(), n as usize)
        };
        assert_eq!(hits(5.0, 5.0), "[]", "no movie");
        let src = "<< /Size [32 16] /Duration 2 /FPS 10 >> animation
                   /scene { 2 2 moveto 12 2 lineto 12 8 lineto 2 8 lineto closepath
                            /ok hitregion fill } def";
        // SAFETY: `src` is a live string.
        assert_eq!(unsafe { pa_load(src.as_ptr(), src.len(), 2.0, 1e6) }, 0);
        assert_eq!(hits(5.0, 5.0), "[]", "nothing drawn yet");
        assert_eq!(pa_render(0.0), 0);
        // Canvas units, y up, whatever the scale.
        assert_eq!(hits(5.0, 5.0), r#"["ok"]"#);
        assert_eq!(hits(5.0, 12.0), "[]");
        pa_unload();
        assert_eq!(hits(5.0, 5.0), "[]", "unloaded");
    }

    /// The same calls the page makes, natively.
    #[test]
    fn the_abi_loads_renders_and_reports() {
        let src = "<< /Size [32 16] /Duration 2 /FPS 10 >> animation
                   /scene { /mousex signal 0 0 setrgbcolor now 16 mul 0 4 16 rectfill } def";
        let buf = pa_alloc(src.len());
        // SAFETY: `buf` has `src.len()` bytes.
        unsafe { std::ptr::copy_nonoverlapping(src.as_ptr(), buf, src.len()) };
        // SAFETY: `buf` holds the source.
        assert_eq!(unsafe { pa_load(buf, src.len(), 2.0, 1e6) }, 0);
        // SAFETY: allocated above with this length.
        unsafe { pa_free(buf, src.len()) };
        let meta = string(pa_meta_ptr(), pa_meta_len());
        assert!(meta.contains("\"pixel_width\":64"), "{meta}");
        assert_eq!(pa_error_len(), 0);

        let name = "mousex";
        // SAFETY: `name` is a live string.
        unsafe { pa_set_signal(name.as_ptr(), name.len(), 1.0) };
        assert_eq!(pa_render(1.0), 0);
        assert_eq!((pa_width(), pa_height()), (64, 32));
        // SAFETY: the pixel buffer is width*height*4 bytes.
        let px = unsafe { std::slice::from_raw_parts(pa_pixels_ptr(), 64 * 32 * 4) };
        // At t=1 the bar starts at x=16 units = 32 px.
        assert_eq!(
            &px[(16 * 64 + 34) * 4..(16 * 64 + 34) * 4 + 4],
            &[255, 0, 0, 255]
        );
        assert_eq!(
            &px[(16 * 64 + 10) * 4..(16 * 64 + 10) * 4 + 4],
            &[0, 0, 0, 255]
        );
        assert!(pa_last_steps() > 0.0);
        // The frame read the clock (`now`): a later time is a new picture,
        // the same time with the same signal is not.
        assert_eq!(pa_unchanged(1.5), 0);
        assert_eq!(pa_unchanged(1.0), 1);
        // SAFETY: `name` is a live string.
        unsafe { pa_set_signal(name.as_ptr(), name.len(), 0.5) };
        assert_eq!(pa_unchanged(1.0), 0, "a signal it read changed");

        // A recorded signal keeps its past: 0 at t=0, 1 at t=1, read half a
        // second late at t=1 is 0.5, a half-red bar.
        let rec = "<< /Size [32 16] /Duration 2 /FPS 10 >> animation
                   /scene { /cpu 0.5 signalago 0 0 setrgbcolor 0 0 32 16 rectfill } def";
        // SAFETY: `rec` is a live string.
        assert_eq!(unsafe { pa_load(rec.as_ptr(), rec.len(), 1.0, 1e6) }, 0);
        let cpu = "cpu";
        // SAFETY: `cpu` is a live string.
        unsafe {
            pa_record_signal(cpu.as_ptr(), cpu.len(), 0.0, 0.0);
            pa_record_signal(cpu.as_ptr(), cpu.len(), 1.0, 1.0);
        }
        assert_eq!(pa_render(1.0), 0);
        // SAFETY: the pixel buffer is width*height*4 bytes.
        let px = unsafe { std::slice::from_raw_parts(pa_pixels_ptr(), 32 * 16 * 4) };
        assert!((126..=129).contains(&px[0]), "{}", px[0]);

        // A bank in one call, beside pa_set_signal: little-endian doubles at
        // an odd address (a page's pa_alloc buffer need not be aligned).
        let bank = "<< /Size [4 4] /Duration 2 >> animation
                    /scene { /audio.band 3 signalbank aload pop setrgbcolor 0 0 4 4 rectfill } def";
        // SAFETY: `bank` is a live string.
        assert_eq!(unsafe { pa_load(bank.as_ptr(), bank.len(), 1.0, 1e6) }, 0);
        let mut bytes = [0u8; 1 + 3 * 8];
        for (k, v) in [1.0f64, 0.5, 0.0].iter().enumerate() {
            bytes[1 + k * 8..9 + k * 8].copy_from_slice(&v.to_le_bytes());
        }
        let prefix = "audio.band";
        // SAFETY: `prefix` is a live string; `bytes[1..]` holds 3 doubles.
        unsafe { pa_set_signal_bank(prefix.as_ptr(), prefix.len(), bytes.as_ptr().add(1), 3) };
        assert_eq!(pa_render(0.0), 0);
        // SAFETY: the pixel buffer is width*height*4 bytes.
        let px = unsafe { std::slice::from_raw_parts(pa_pixels_ptr(), 4 * 4 * 4) };
        assert_eq!((px[0], px[2]), (255, 0));
        assert!((127..=128).contains(&px[1]), "{}", px[1]);
        // SAFETY: as above; each reading is 3 doubles.
        unsafe {
            let zero = [0u8; 24];
            let one: Vec<u8> = (0..3).flat_map(|_| 1.0f64.to_le_bytes()).collect();
            pa_record_signal_bank(prefix.as_ptr(), prefix.len(), 0.0, zero.as_ptr(), 3);
            pa_record_signal_bank(prefix.as_ptr(), prefix.len(), 1.0, one.as_ptr(), 3);
        }
        assert_eq!(pa_render(0.5), 0);
        // SAFETY: the pixel buffer is width*height*4 bytes.
        let px = unsafe { std::slice::from_raw_parts(pa_pixels_ptr(), 4 * 4 * 4) };
        assert!((127..=128).contains(&px[2]), "{}", px[2]);

        let bad = "<< /Size [32 16] >> animation /scene { nosuchword } def";
        // SAFETY: `bad` is a live string.
        assert_eq!(unsafe { pa_load(bad.as_ptr(), bad.len(), 0.0, 0.0) }, 0);
        assert_eq!(pa_render(0.0), 1);
        assert_eq!(pa_unchanged(0.0), 0, "a failed frame is drawn again");
        let err = string(pa_error_ptr(), pa_error_len());
        assert!(
            err.contains("\"kind\":\"undefined\"") && err.contains("nosuchword"),
            "{err}"
        );
        assert!(string(pa_error_text_ptr(), pa_error_text_len()).contains("frame 0"));
        // Parameters at load, a catalog entry by name, events from the host.
        let set = |k: &str, v: &str| {
            // SAFETY: both are live strings.
            unsafe { pa_param(k.as_ptr(), k.len(), v.as_ptr(), v.len()) }
        };
        let prog = "<< /Size [8 8] /Duration 1 >> animation
                    /Level 0 param /level exch def /Name () param /nm exch def
                    /scene { level nm length 10 div add /tap sinceevent 1 lt { 1 } { 0 } ifelse
                             /tap eventcount 4 div setrgbcolor 0 0 8 8 rectfill } def";
        set("Level", "0.5");
        set("Name", "abc");
        // SAFETY: `prog` is a live string.
        assert_eq!(unsafe { pa_load(prog.as_ptr(), prog.len(), 1.0, 1e6) }, 0);
        let tap = "tap";
        // SAFETY: `tap` is a live string.
        unsafe { pa_event(tap.as_ptr(), tap.len(), 2.0) };
        assert_eq!(pa_render(1.5), 0);
        // SAFETY: 8x8 RGBA.
        let px = unsafe { std::slice::from_raw_parts(pa_pixels_ptr(), 4) };
        assert_eq!(&px[..3], &[204, 0, 0], "params at load, no event yet");
        assert_eq!(pa_render(2.5), 0);
        // SAFETY: 8x8 RGBA.
        let px = unsafe { std::slice::from_raw_parts(pa_pixels_ptr(), 4) };
        assert_eq!(&px[..3], &[204, 255, 64], "the event landed at 2.0");
        // SAFETY: `tap` is a live string.
        unsafe { pa_clear_events(tap.as_ptr(), tap.len()) };
        assert_eq!(pa_render(2.5), 0);
        // SAFETY: 8x8 RGBA.
        let px = unsafe { std::slice::from_raw_parts(pa_pixels_ptr(), 4) };
        assert_eq!(&px[..3], &[204, 0, 0], "events cleared");
        // The values were for one load: the next load has the defaults.
        // SAFETY: `prog` is a live string.
        assert_eq!(unsafe { pa_load(prog.as_ptr(), prog.len(), 1.0, 1e6) }, 0);
        assert_eq!(pa_render(0.0), 0);
        // SAFETY: 8x8 RGBA.
        let px = unsafe { std::slice::from_raw_parts(pa_pixels_ptr(), 4) };
        assert_eq!(px[0], 0);

        let name = "spinner";
        // SAFETY: `name` is a live string.
        let n = unsafe { pa_catalog(name.as_ptr(), name.len()) };
        assert!(n > 0);
        let src = string(pa_out_ptr(), pa_out_len());
        assert!(src.contains("/Title"), "{src}");
        let missing = "no-such-entry";
        // SAFETY: a live string.
        assert_eq!(unsafe { pa_catalog(missing.as_ptr(), missing.len()) }, -1);
        assert!(pa_catalog_names() > 0);
        assert!(
            string(pa_out_ptr(), pa_out_len())
                .lines()
                .any(|l| l == "clock-digital")
        );

        // What the program printed: the setup's after the load, each
        // frame's after its render, and nothing twice.
        let talk = "(setup) print << /Size [8 8] /Duration 1 >> animation
                    /scene { (t=) print now == 0 0 8 8 rectfill } def";
        // SAFETY: `talk` is a live string.
        assert_eq!(unsafe { pa_load(talk.as_ptr(), talk.len(), 1.0, 1e6) }, 0);
        assert!(pa_take_printed() > 0);
        assert_eq!(string(pa_out_ptr(), pa_out_len()), "setup");
        assert_eq!(pa_take_printed(), 0, "taken once");
        assert_eq!(pa_render(0.5), 0);
        pa_take_printed();
        assert_eq!(string(pa_out_ptr(), pa_out_len()), "t=0.5\n");
        let fails = "<< /Size [8 8] >> animation /scene { (before) print nosuchword } def";
        // SAFETY: `fails` is a live string.
        assert_eq!(unsafe { pa_load(fails.as_ptr(), fails.len(), 1.0, 1e6) }, 0);
        assert_eq!(pa_render(0.0), 1);
        assert!(string(pa_error_ptr(), pa_error_len()).contains("\"printed\":\"before\""));
        pa_take_printed();
        assert_eq!(string(pa_out_ptr(), pa_out_len()), "before");
        pa_unload();
        assert_eq!(pa_take_printed(), 0, "no movie, nothing printed");

        // A text signal reaches the program as data; cleared, the default.
        let show = "<< /Size [8 8] >> animation /scene { /title (none) textsignal print } def";
        // SAFETY: `show` is a live string.
        assert_eq!(unsafe { pa_load(show.as_ptr(), show.len(), 1.0, 1e6) }, 0);
        let (title, value) = ("title", "Grüße } quit");
        // SAFETY: live strings.
        unsafe { pa_set_text(title.as_ptr(), title.len(), value.as_ptr(), value.len()) };
        assert_eq!(pa_render(0.0), 0);
        pa_take_printed();
        assert_eq!(string(pa_out_ptr(), pa_out_len()), value);
        // SAFETY: a live string.
        unsafe { pa_clear_text(title.as_ptr(), title.len()) };
        assert_eq!(pa_unchanged(0.0), 0, "a text it read changed");
        assert_eq!(pa_render(0.0), 0);
        pa_take_printed();
        assert_eq!(string(pa_out_ptr(), pa_out_len()), "none");

        // A native thread must not leave an interpreter for thread-local
        // teardown to drop (the interpreter's own thread-locals may go
        // first); the browser has no such teardown.
        pa_unload();
    }
}
