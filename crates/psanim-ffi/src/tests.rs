//! The C ABI, called from Rust as a host would call it.

use super::*;

fn s(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: the exports return NUL-terminated strings.
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

fn c(text: &str) -> CString {
    CString::new(text).unwrap()
}

struct H(*mut PsanimMovie);

impl H {
    fn new() -> H {
        let h = psanim_new();
        assert!(!h.is_null());
        H(h)
    }
    fn load(&self, src: &str, opts: PsanimOptions) -> i32 {
        // SAFETY: a live handle and string.
        unsafe { psanim_load(self.0, c(src).as_ptr(), &opts) }
    }
    fn render(&self, t: f64) -> i32 {
        // SAFETY: a live handle.
        unsafe { psanim_render(self.0, t) }
    }
    fn error(&self) -> String {
        // SAFETY: a live handle.
        s(unsafe { psanim_error(self.0) })
    }
    fn pixels(&self) -> Vec<u8> {
        let mut n = 0usize;
        // SAFETY: a live handle; the buffer is `n` bytes.
        unsafe {
            let p = psanim_pixels(self.0, &mut n);
            std::slice::from_raw_parts(p, n).to_vec()
        }
    }
    fn size(&self) -> (u32, u32) {
        // SAFETY: a live handle.
        unsafe { (psanim_width(self.0), psanim_height(self.0)) }
    }
    /// Run `f` on the handle's worker thread.
    fn on_worker(&self, f: impl FnOnce() + Send + 'static) {
        // SAFETY: a live handle.
        let m = unsafe { handle(self.0) }.unwrap();
        assert!(m.lock().call(None, move |_, _| f()).is_ok());
    }
}

impl Drop for H {
    fn drop(&mut self) {
        // SAFETY: the handle is live and not used after.
        unsafe { psanim_close(self.0) };
    }
}

const BAR: &str = "<< /Size [32 16] /Duration 2 /FPS 10 >> animation
                   /scene { /mousex signal 0 0 setrgbcolor now 16 mul 0 4 16 rectfill } def";

fn opts(scale: f64) -> PsanimOptions {
    PsanimOptions {
        scale,
        ..PsanimOptions::default()
    }
}

#[test]
fn loads_renders_and_takes_inputs() {
    let h = H::new();
    assert_eq!(h.load(BAR, opts(2.0)), 0, "{}", h.error());
    // SAFETY: a live handle.
    let meta = s(unsafe { psanim_meta(h.0) });
    assert!(meta.contains("\"pixel_width\":64"), "{meta}");
    // SAFETY: a live handle and string.
    assert_eq!(
        unsafe { psanim_set_signal(h.0, c("mousex").as_ptr(), 1.0) },
        0
    );
    assert_eq!(h.render(1.0), 0, "{}", h.error());
    assert_eq!(h.size(), (64, 32));
    let px = h.pixels();
    assert_eq!(px.len(), 64 * 32 * 4);
    assert_eq!(&px[(16 * 64 + 34) * 4..][..4], &[255, 0, 0, 255]);
    assert_eq!(&px[(16 * 64 + 10) * 4..][..4], &[0, 0, 0, 255]);

    // A copy into the caller's buffer, and the size it needs.
    let mut buf = vec![0u8; px.len()];
    // SAFETY: a live handle; `buf` has `buf.len()` bytes.
    let n = unsafe { psanim_copy_pixels(h.0, buf.as_mut_ptr(), buf.len()) };
    assert_eq!((n, &buf), (px.len(), &px));
    // SAFETY: a live handle; a null buffer only asks the size.
    assert_eq!(
        unsafe { psanim_copy_pixels(h.0, std::ptr::null_mut(), 0) },
        px.len()
    );

    // Parameters for one load, events from the host.
    let prog = "<< /Size [8 8] /Duration 1 >> animation
                /Level 0 param /level exch def /Name () param /nm exch def
                /scene { level nm length 10 div add /tap sinceevent 1 lt { 1 } { 0 } ifelse
                         /tap eventcount 4 div setrgbcolor 0 0 8 8 rectfill (hi) = } def";
    // SAFETY: a live handle and strings.
    unsafe {
        assert_eq!(psanim_param(h.0, c("Level").as_ptr(), c("0.5").as_ptr()), 0);
        assert_eq!(psanim_param(h.0, c("Name").as_ptr(), c("abc").as_ptr()), 0);
    }
    assert_eq!(h.load(prog, opts(1.0)), 0, "{}", h.error());
    // SAFETY: a live handle and string.
    unsafe { psanim_event(h.0, c("tap").as_ptr(), 2.0) };
    assert_eq!(h.render(1.5), 0);
    assert_eq!(&h.pixels()[..3], &[204, 0, 0]);
    assert_eq!(h.render(2.5), 0);
    assert_eq!(&h.pixels()[..3], &[204, 255, 64]);
    // SAFETY: a live handle.
    assert_eq!(s(unsafe { psanim_output(h.0) }), "hi\nhi\n");
    // SAFETY: a live handle and string.
    unsafe { psanim_clear_events(h.0, c("tap").as_ptr()) };
    assert_eq!(h.render(2.5), 0);
    assert_eq!(&h.pixels()[..3], &[204, 0, 0]);
    // The values were for one load.
    assert_eq!(h.load(prog, opts(1.0)), 0);
    assert_eq!(h.render(0.0), 0);
    assert_eq!(h.pixels()[0], 0);

    // An array as JSON (#75); a bad one drops the values given before it.
    let arr = "<< /Size [8 8] /Duration 1 >> animation
               /Level 0 param /level exch def /G [0] param /g exch def
               /scene { g 1 get 10 div level add 0 0 setrgbcolor 0 0 8 8 rectfill } def";
    // SAFETY: a live handle and strings.
    unsafe {
        assert_eq!(psanim_param(h.0, c("Level").as_ptr(), c("0.5").as_ptr()), 0);
        assert_eq!(
            psanim_param_json(h.0, c("G").as_ptr(), c("[1, 2]").as_ptr()),
            0
        );
    }
    assert_eq!(h.load(arr, opts(1.0)), 0, "{}", h.error());
    assert_eq!(h.render(0.0), 0);
    assert_eq!(h.pixels()[0], 179); // 0.2 + 0.5
    // SAFETY: a live handle and strings.
    unsafe {
        assert_eq!(psanim_param(h.0, c("Level").as_ptr(), c("0.5").as_ptr()), 0);
        assert_eq!(
            psanim_param_json(h.0, c("G").as_ptr(), c("[1, {").as_ptr()),
            1
        );
    }
    assert!(h.error().contains("\"kind\":\"param\""), "{}", h.error());
    let solo = "<< /Size [8 8] /Duration 1 >> animation /Level 0 param /level exch def
                /scene { level 0 0 setrgbcolor 0 0 8 8 rectfill } def";
    assert_eq!(h.load(solo, opts(1.0)), 0);
    assert_eq!(h.render(0.0), 0);
    assert_eq!(
        h.pixels()[0],
        0,
        "the Level given before the bad value was dropped"
    );

    // A recorded signal keeps its past.
    let rec = "<< /Size [32 16] /Duration 2 /FPS 10 >> animation
               /scene { /cpu 0.5 signalago 0 0 setrgbcolor 0 0 32 16 rectfill } def";
    assert_eq!(h.load(rec, opts(1.0)), 0);
    // SAFETY: a live handle and string.
    unsafe {
        psanim_record_signal(h.0, c("cpu").as_ptr(), 0.0, 0.0);
        psanim_record_signal(h.0, c("cpu").as_ptr(), 1.0, 1.0);
    }
    assert_eq!(h.render(1.0), 0);
    assert!((126..=129).contains(&h.pixels()[0]));

    // A bank of signals in one call, beside psanim_set_signal: three
    // members, read back as red, green and blue.
    let bank = "<< /Size [4 4] /Duration 2 >> animation
                /scene { /audio.band 3 signalbank aload pop setrgbcolor 0 0 4 4 rectfill } def";
    assert_eq!(h.load(bank, opts(1.0)), 0);
    let vals = [1.0, 0.5, 0.0];
    // SAFETY: a live handle and string; three doubles.
    assert_eq!(
        unsafe { psanim_set_signal_bank(h.0, c("audio.band").as_ptr(), vals.as_ptr(), 3) },
        0
    );
    assert_eq!(h.render(0.0), 0, "{}", h.error());
    assert_eq!(h.pixels()[0], 255);
    assert!((127..=128).contains(&h.pixels()[1]), "{}", h.pixels()[1]);
    assert_eq!(h.pixels()[2], 0);
    // The record form keeps the past: 0 at t=0, 1 at t=1, so 0.5 at 0.5.
    // SAFETY: a live handle and string; three doubles.
    unsafe {
        let p = c("audio.band");
        assert_eq!(
            psanim_record_signal_bank(h.0, p.as_ptr(), 0.0, [0.0; 3].as_ptr(), 3),
            0
        );
        assert_eq!(
            psanim_record_signal_bank(h.0, p.as_ptr(), 1.0, [1.0; 3].as_ptr(), 3),
            0
        );
    }
    assert_eq!(h.render(0.5), 0);
    assert!((127..=128).contains(&h.pixels()[2]), "{}", h.pixels()[2]);
    // Null values with members, and too many members, are refused.
    // SAFETY: a live handle and string; the null pointer is not read.
    unsafe {
        let p = c("audio.band");
        assert_eq!(
            psanim_set_signal_bank(h.0, p.as_ptr(), std::ptr::null(), 3),
            1
        );
        assert!(h.error().contains("argument"), "{}", h.error());
        assert_eq!(
            psanim_set_signal_bank(h.0, p.as_ptr(), std::ptr::null(), 0),
            0
        );
        let many = vec![0.0; 1025];
        assert_eq!(
            psanim_record_signal_bank(h.0, p.as_ptr(), 0.0, many.as_ptr(), 1025),
            1
        );
        assert!(h.error().contains("at most 1024"), "{}", h.error());
        assert_eq!(
            psanim_set_signal_bank(h.0, std::ptr::null(), vals.as_ptr(), 3),
            1
        );
    }

    // Premultiplied on request: half-transparent red.
    let half = "<< /Size [4 4] /Duration 1 /Background /transparent >> animation
                /scene { 0.5 { 1 0 0 setrgbcolor 0 0 4 4 rectfill } faded } def";
    let pm = PsanimOptions {
        premultiplied: 1,
        ..opts(1.0)
    };
    assert_eq!(h.load(half, pm), 0, "{}", h.error());
    assert_eq!(h.render(0.0), 0, "{}", h.error());
    let px = h.pixels();
    assert!(
        px[3] > 100 && px[3] < 160 && px[0] == px[3],
        "{:?}",
        &px[..4]
    );
    let straight = opts(1.0);
    assert_eq!(h.load(half, straight), 0);
    assert_eq!(h.render(0.0), 0);
    assert_eq!(h.pixels()[0], 255);

    // SAFETY: a live handle.
    assert_eq!(unsafe { psanim_unload(h.0) }, 0);
    assert_eq!(h.render(0.0), 1);
    assert!(h.error().contains("\"kind\":\"nomovie\""), "{}", h.error());
}

#[test]
fn errors_are_reported_and_the_handle_goes_on() {
    let h = H::new();
    assert_eq!(
        h.load(
            "<< /Size [8 8] >> animation /scene { nosuchword } def",
            opts(1.0)
        ),
        0
    );
    assert_eq!(h.render(0.0), 1);
    let e = h.error();
    assert!(
        e.contains("\"kind\":\"undefined\"") && e.contains("nosuchword"),
        "{e}"
    );
    // SAFETY: a live handle.
    assert!(s(unsafe { psanim_error_text(h.0) }).contains("frame 0"));
    // A load that fails.
    assert_eq!(h.load("<< /Size [8 8 >> animation", opts(1.0)), 1);
    assert!(!h.error().is_empty());
    assert_eq!(h.render(0.0), 1);
    // A missing catalog entry, and bad arguments.
    // SAFETY: a live handle and string; a null options pointer.
    assert_eq!(
        unsafe { psanim_load_entry(h.0, c("no-such-entry").as_ptr(), std::ptr::null()) },
        1
    );
    assert!(h.error().contains("nocatalog"), "{}", h.error());
    // SAFETY: a live handle; null strings are refused, not read.
    unsafe {
        assert_eq!(psanim_load(h.0, std::ptr::null(), std::ptr::null()), 1);
        assert!(h.error().contains("argument"));
        assert_eq!(psanim_set_signal(h.0, std::ptr::null(), 1.0), 1);
    }
    // A null handle.
    // SAFETY: null handles are allowed.
    unsafe {
        assert_eq!(psanim_render(std::ptr::null_mut(), 0.0), -1);
        assert_eq!(s(psanim_error(std::ptr::null_mut())), "");
        assert_eq!(psanim_width(std::ptr::null_mut()), 0);
        psanim_close(std::ptr::null_mut());
    }
    // And it still works.
    assert_eq!(h.load(BAR, opts(1.0)), 0);
    assert_eq!(h.render(0.5), 0);
    assert!(h.error().is_empty());
}

#[test]
fn catalog_by_name_and_static_strings() {
    let names = s(psanim_catalog_names());
    assert!(names.lines().any(|l| l == "clock-digital"), "{names}");
    // SAFETY: a NUL-terminated string.
    let src = s(unsafe { psanim_catalog_source(c("spinner").as_ptr()) });
    assert!(src.contains("/Title"));
    // SAFETY: a NUL-terminated string.
    assert!(unsafe { psanim_catalog_source(c("nope").as_ptr()) }.is_null());
    assert_eq!(s(psanim_version()), env!("CARGO_PKG_VERSION"));

    let h = H::new();
    // SAFETY: a live handle and strings.
    unsafe {
        psanim_param(h.0, c("Start").as_ptr(), c("12:34:56").as_ptr());
        let o = PsanimOptions {
            height: 44,
            ..PsanimOptions::default()
        };
        assert_eq!(
            psanim_load_entry(h.0, c("clock-digital").as_ptr(), &o),
            0,
            "{}",
            h.error()
        );
    }
    assert_eq!(h.render(1.0), 0, "{}", h.error());
    assert_eq!(h.size(), (132, 44));
    assert!(h.pixels().chunks(4).filter(|p| p[3] > 0).count() > 500);
}

#[test]
fn voices_are_the_engines_samples_and_errors_are_reported() {
    let names = s(psanim_voice_names());
    assert_eq!(
        names.lines().collect::<Vec<_>>(),
        psanim::voice::names().collect::<Vec<_>>()
    );
    for name in psanim::voice::names() {
        let mut len = 99;
        // SAFETY: NUL-terminated strings and a writable length.
        let p = unsafe { psanim_voice(c(name).as_ptr(), std::ptr::null(), 44100, &mut len) };
        assert!(!p.is_null(), "{name}: {}", s(psanim_voice_error()));
        assert!(s(psanim_voice_error()).is_empty());
        // SAFETY: psanim_voice's buffer and its length.
        let got = unsafe { std::slice::from_raw_parts(p, len) }.to_vec();
        // SAFETY: the buffer and its length, freed once.
        unsafe { psanim_voice_free(p, len) };
        let want = psanim::voice::render(name, &Default::default(), 44100).unwrap();
        assert_eq!(
            got.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            want.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            "{name}"
        );
    }
    let mut len = 0;
    // SAFETY: NUL-terminated strings; a null length is allowed.
    unsafe {
        let p = psanim_voice(
            c("glide").as_ptr(),
            c(r#"{"From":220,"Pitch":745.1,"Hold":0.45,"Pan":0.5}"#).as_ptr(),
            48000,
            std::ptr::null_mut(),
        );
        assert!(!p.is_null());
        // The length a host would have been told: 1.35 s at 48 kHz.
        psanim_voice_free(p, 64800);
        assert!(psanim_voice(c("boing").as_ptr(), c("").as_ptr(), 48000, &mut len).is_null());
        assert_eq!(len, 0);
        assert!(s(psanim_voice_error()).contains("no built-in voice boing"));
        let bad = psanim_voice(
            c("tone").as_ptr(),
            c(r#"{"Gain":3}"#).as_ptr(),
            48000,
            &mut len,
        );
        assert!(bad.is_null());
        assert!(s(psanim_voice_error()).contains("/Gain 3"));
        assert!(psanim_voice(std::ptr::null(), std::ptr::null(), 48000, &mut len).is_null());
        assert!(s(psanim_voice_error()).contains("null"));
        psanim_voice_free(std::ptr::null_mut(), 0);
    }
}

#[test]
fn movies_on_many_handles_and_threads() {
    let hs: Vec<H> = (0..4).map(|_| H::new()).collect();
    for (i, h) in hs.iter().enumerate() {
        assert_eq!(h.load(BAR, opts(1.0 + i as f64)), 0);
    }
    // Handles are usable from any thread.
    let ptrs: Vec<usize> = hs.iter().map(|h| h.0 as usize).collect();
    let sizes: Vec<(u32, u32)> = std::thread::scope(|scope| {
        let joins: Vec<_> = ptrs
            .iter()
            .map(|&p| {
                scope.spawn(move || {
                    let h = p as *mut PsanimMovie;
                    for k in 0..5 {
                        // SAFETY: a live handle, used by this thread alone.
                        assert_eq!(unsafe { psanim_render(h, k as f64 * 0.3) }, 0);
                    }
                    // SAFETY: as above.
                    unsafe { (psanim_width(h), psanim_height(h)) }
                })
            })
            .collect();
        joins.into_iter().map(|j| j.join().unwrap()).collect()
    });
    assert_eq!(sizes, vec![(32, 16), (64, 32), (96, 48), (128, 64)]);
}

#[test]
fn a_runaway_frame_stops_at_its_budget_and_keeps_the_last_frame() {
    let h = H::new();
    let spin = "<< /Size [8 8] /Duration 2 >> animation
                /scene { now 1 gt { { } loop } if 0 0 8 8 rectfill } def";
    let o = PsanimOptions {
        timeout_ms: 1000.0,
        ..opts(1.0)
    };
    assert_eq!(h.load(spin, o), 0, "{}", h.error());
    assert_eq!(h.render(0.5), 0, "{}", h.error());
    let before = h.pixels();
    let t0 = Instant::now();
    assert_eq!(h.render(1.5), 1);
    // It returned; it did not hang (a loose bound for shared runners).
    assert!(t0.elapsed() < Duration::from_secs(5), "{:?}", t0.elapsed());
    let e = h.error();
    // The engine stopped itself at its time limit: the same movie goes on.
    assert!(e.contains("\"kind\":\"limitexceeded\""), "{e}");
    // The failed frame left the last good one, its size and pixels agreeing.
    assert_eq!(h.size(), (8, 8));
    assert_eq!(h.pixels(), before);
    assert_eq!(h.render(0.5), 0, "{}", h.error());
}

/// #276: a frame stopped at its time budget inside a `save`, a `gsave` and
/// a pkmotion layer; the frames after it are a fresh handle's, not
/// `invalidrestore`. Pure and stateful: a persistent movie paints every
/// frame before the one asked for, so one that never finishes cannot be
/// passed (the engine's own tests stop persistent frames by steps).
#[test]
fn frames_after_one_stopped_at_its_budget_are_a_fresh_handles() {
    let draw = "save gsave 0.2 setgray 0 0 8 8 rectfill grestore \
                0.5 [/rise 0.8] { frame 7 eq { { } loop } if 1 0 0 setrgbcolor 2 2 4 4 rectfill } enters \
                restore";
    for setup in ["", "/n 0 def /step { /n n 1 add def } def"] {
        let src = format!(
            "<< /Size [8 8] /Duration 2 /FPS 10 >> animation /pkmotion use {setup}
             /scene {{ {draw} }} def"
        );
        let o = PsanimOptions {
            timeout_ms: 300.0,
            ..opts(1.0)
        };
        let fresh = H::new();
        assert_eq!(fresh.load(&src, o), 0, "{}", fresh.error());
        let want: Vec<Vec<u8>> = [0.8, 1.1, 0.3]
            .iter()
            .map(|&t| {
                assert_eq!(fresh.render(t), 0, "{}", fresh.error());
                fresh.pixels()
            })
            .collect();
        let h = H::new();
        assert_eq!(h.load(&src, o), 0, "{}", h.error());
        assert_eq!(h.render(0.6), 0, "{}", h.error());
        assert_eq!(h.render(0.7), 1);
        let e = h.error();
        assert!(e.contains("\"kind\":\"limitexceeded\""), "{setup}: {e}");
        for (t, want) in [0.8, 1.1, 0.3].iter().zip(&want) {
            assert_eq!(h.render(*t), 0, "{setup}, t={t}: {}", h.error());
            assert!(
                h.pixels() == *want,
                "{setup}, t={t}: differs from a fresh handle"
            );
        }
    }
}

#[test]
fn many_short_ticks_past_the_budget_are_interrupted() {
    // Each tick is far under the per-tick time limit, but a frame far
    // ahead needs millions of them: the library's interrupt stops it.
    let h = H::new();
    let src = "<< /Size [8 8] /Duration 100000 /FPS 10 /StepRate 1000 >> animation
               /n 0 def /step { /n n 1 add def } def
               /scene { 0 0 8 8 rectfill } def";
    let o = PsanimOptions {
        timeout_ms: 1000.0,
        ..opts(1.0)
    };
    assert_eq!(h.load(src, o), 0, "{}", h.error());
    let t0 = Instant::now();
    assert_eq!(h.render(90000.0), 1);
    assert!(t0.elapsed() < Duration::from_secs(5), "{:?}", t0.elapsed());
    let e = h.error();
    assert!(e.contains("\"kind\":\"interrupt\""), "{e}");
    // The movie goes on.
    assert_eq!(h.render(0.5), 0, "{}", h.error());
}

#[test]
fn timeouts_a_host_might_pass() {
    assert_eq!(timeout_of(0.0), Some(DEFAULT_TIMEOUT));
    assert_eq!(timeout_of(f64::NAN), Some(DEFAULT_TIMEOUT));
    assert_eq!(timeout_of(-1.0), None);
    assert_eq!(timeout_of(f64::INFINITY), None);
    assert_eq!(timeout_of(1e300), None);
    assert_eq!(timeout_of(250.0), Some(Duration::from_millis(250)));
    let h = H::new();
    let o = PsanimOptions {
        timeout_ms: f64::INFINITY,
        ..opts(1.0)
    };
    assert_eq!(h.load(BAR, o), 0, "{}", h.error());
    assert_eq!(h.render(0.5), 0);
}

#[test]
fn a_stuck_worker_is_abandoned_and_the_handle_goes_on() {
    let h = H::new();
    assert_eq!(h.load(BAR, opts(1.0)), 0);
    // Work that neither the time limit nor the interrupt can stop.
    // SAFETY: a live handle.
    let m = unsafe { handle(h.0) }.unwrap();
    let t0 = Instant::now();
    let r = m.lock().call(Some(Duration::from_millis(200)), |_, _| {
        std::thread::sleep(Duration::from_secs(2));
    });
    assert!(matches!(r, Err(Fail::Timeout(_))));
    assert!(t0.elapsed() < Duration::from_secs(5), "{:?}", t0.elapsed());
    // Counted while it runs (no other test abandons a thread), and not
    // after it ends.
    assert_eq!(psanim_stuck_threads(), 1);
    assert_eq!(h.render(0.5), 1);
    assert!(h.error().contains("nomovie"), "{}", h.error());
    assert_eq!(h.load(BAR, opts(1.0)), 0);
    assert_eq!(h.render(0.5), 0);
    let t1 = Instant::now();
    while psanim_stuck_threads() > 0 && t1.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(psanim_stuck_threads(), 0);
}

#[test]
fn a_success_clears_the_last_error() {
    let h = H::new();
    assert_eq!(h.render(0.0), 1);
    assert!(!h.error().is_empty());
    // SAFETY: a live handle and strings.
    unsafe {
        assert_eq!(psanim_param(h.0, c("A").as_ptr(), c("1").as_ptr()), 0);
        assert_eq!(h.error(), "");
        assert_eq!(s(psanim_error_text(h.0)), "");
        assert_eq!(h.render(0.0), 1);
        assert_eq!(psanim_unload(h.0), 0);
        assert_eq!(h.error(), "");
        assert_eq!(h.load(BAR, opts(1.0)), 0);
        assert_eq!(h.render(9.0), 0);
        assert_eq!(psanim_set_signal(h.0, std::ptr::null(), 1.0), 1);
        assert!(!h.error().is_empty());
        assert_eq!(psanim_set_signal(h.0, c("mousex").as_ptr(), 1.0), 0);
        assert_eq!(h.error(), "");
        assert_eq!(s(psanim_error_text(h.0)), "");
    }
}

#[test]
fn last_steps_counts_failed_frames_and_resets() {
    let h = H::new();
    let src = "<< /Size [4 4] /Duration 2 >> animation
               /scene { 0 1 now 1 gt { 1000000 } { 10 } ifelse { pop } for 0 0 4 4 rectfill } def";
    let o = PsanimOptions {
        max_steps: 5000.0,
        ..opts(1.0)
    };
    assert_eq!(h.load(src, o), 0, "{}", h.error());
    assert_eq!(h.render(0.5), 0, "{}", h.error());
    // SAFETY: a live handle.
    let ok = unsafe { psanim_last_steps(h.0) };
    assert!(ok > 0.0);
    assert_eq!(h.render(1.5), 1);
    assert!(h.error().contains("limitexceeded"), "{}", h.error());
    // SAFETY: a live handle.
    let failed = unsafe { psanim_last_steps(h.0) };
    assert!(failed > ok, "{failed} after {ok}");
    assert_eq!(h.load(src, o), 0);
    // SAFETY: a live handle.
    assert_eq!(unsafe { psanim_last_steps(h.0) }, 0.0);
    assert_eq!(h.render(0.5), 0);
    // SAFETY: a live handle.
    unsafe {
        assert!(psanim_last_steps(h.0) > 0.0);
        assert_eq!(psanim_unload(h.0), 0);
        assert_eq!(psanim_last_steps(h.0), 0.0);
    }
}

#[test]
fn realtime_and_usertime_read_movie_time() {
    let h = H::new();
    let src = "<< /Size [1 1] >> animation /scene { realtime == usertime == } def";
    assert_eq!(h.load(src, opts(1.0)), 0, "{}", h.error());
    assert_eq!(h.render(1.5), 0);
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(h.render(1.5), 0);
    // SAFETY: a live handle.
    assert_eq!(s(unsafe { psanim_output(h.0) }), "1500\n1500\n1500\n1500\n");
}

#[test]
fn an_engine_panic_poisons_the_movie_not_the_handle() {
    let h = H::new();
    let other = H::new();
    assert_eq!(h.load(BAR, opts(1.0)), 0);
    assert_eq!(other.load(BAR, opts(1.0)), 0);
    h.on_worker(|| psanim::test_panic_in(Some("now")));
    assert_eq!(h.render(0.5), 1);
    assert!(h.error().contains("\"kind\":\"panic\""), "{}", h.error());
    // SAFETY: a live handle.
    assert_eq!(unsafe { psanim_poisoned(h.0) }, 1);
    assert_eq!(h.render(0.6), 1);
    assert!(h.error().contains("\"kind\":\"panic\""));
    // Other handles are untouched.
    assert_eq!(other.render(0.5), 0);
    // A new load runs on a fresh thread, where nothing panics.
    assert_eq!(h.load(BAR, opts(1.0)), 0);
    // SAFETY: a live handle.
    assert_eq!(unsafe { psanim_poisoned(h.0) }, 0);
    assert_eq!(h.render(0.5), 0, "{}", h.error());
}

#[test]
fn a_panic_outside_the_engine_is_caught_on_the_worker() {
    let h = H::new();
    assert_eq!(h.load(BAR, opts(1.0)), 0);
    // SAFETY: a live handle.
    let m = unsafe { handle(h.0) }.unwrap();
    let r = m
        .lock()
        .call(None, |_, _| -> () { panic!("a bug in the glue") });
    assert!(matches!(r, Err(Fail::Panic)));
    assert_eq!(h.load(BAR, opts(1.0)), 0);
    assert_eq!(h.render(0.5), 0);
}

#[test]
fn unchanged_says_when_a_frame_would_repeat() {
    let h = H::new();
    let unchanged = |t: f64| {
        // SAFETY: a live handle.
        unsafe { psanim_unchanged(h.0, t) }
    };
    // A light on a signal: no clock.
    let light = "<< /Size [8 8] /Duration 2 /FPS 10 >> animation
                 /scene { /build signal 100 div 0 0 setrgbcolor 0 0 8 8 rectfill } def";
    assert_eq!(h.load(light, opts(1.0)), 0, "{}", h.error());
    assert_eq!(unchanged(0.0), 0, "nothing rendered yet");
    let name = c("build");
    // SAFETY: a live handle and string.
    let set = |v: f64| unsafe { psanim_set_signal(h.0, name.as_ptr(), v) };
    set(0.0);
    assert_eq!(h.render(0.0), 0);
    let green = h.pixels();
    set(0.0);
    assert_eq!(unchanged(1.5), 1, "the same signal at another time");
    assert_eq!(h.render(1.5), 0);
    assert_eq!(h.pixels(), green);
    set(100.0);
    assert_eq!(unchanged(1.5), 0, "a new value");
    // A frame that reads the clock.
    assert_eq!(h.load(BAR, opts(1.0)), 0);
    assert_eq!(h.render(0.5), 0);
    assert_eq!(unchanged(0.5), 1);
    assert_eq!(unchanged(0.6), 0);
    // A failed frame, a poisoned movie, an unloaded one: no.
    assert_eq!(
        h.load(
            "<< /Size [8 8] >> animation /scene { nosuchword } def",
            opts(1.0)
        ),
        0
    );
    assert_eq!(h.render(0.0), 1);
    assert_eq!(unchanged(0.0), 0);
    assert_eq!(h.load(BAR, opts(1.0)), 0);
    assert_eq!(h.render(0.5), 0);
    h.on_worker(|| psanim::test_panic_in(Some("now")));
    assert_eq!(h.render(0.5), 1);
    assert_eq!(unchanged(0.5), 0, "poisoned");
    assert_eq!(h.load(BAR, opts(1.0)), 0);
    assert_eq!(h.render(0.5), 0);
    // SAFETY: a live handle.
    assert_eq!(unsafe { psanim_unload(h.0) }, 0);
    assert_eq!(unchanged(0.5), 0, "unloaded");
    // SAFETY: a null handle is allowed.
    assert_eq!(unsafe { psanim_unchanged(std::ptr::null_mut(), 0.0) }, -1);
}

#[test]
fn last_steps_belong_to_the_frame_just_tried() {
    let h = H::new();
    let steps = || {
        // SAFETY: a live handle.
        unsafe { psanim_last_steps(h.0) }
    };
    let counted = PsanimOptions {
        max_steps: 1e9,
        ..opts(1.0)
    };
    assert_eq!(h.load(BAR, counted), 0, "{}", h.error());
    assert_eq!(h.render(0.5), 0, "{}", h.error());
    assert!(steps() > 0.0, "a counted frame has steps");
    // A frame that panics poisons the movie; the renders it then refuses
    // ran nothing, so they have no steps.
    h.on_worker(|| psanim::test_panic_in(Some("now")));
    assert_eq!(h.render(0.6), 1);
    assert!(h.error().contains("\"kind\":\"panic\""), "{}", h.error());
    assert_eq!(h.render(0.7), 1);
    assert_eq!(steps(), 0.0, "a refused render keeps no steps");
    // No movie: the same.
    // SAFETY: a live handle.
    assert_eq!(unsafe { psanim_unload(h.0) }, 0);
    assert_eq!(h.render(0.5), 1);
    assert_eq!(steps(), 0.0);
}

#[test]
fn frame_reads_list_what_the_last_frame_read() {
    let h = H::new();
    // SAFETY: a live handle.
    let reads = || s(unsafe { psanim_frame_reads(h.0) });
    assert_eq!(reads(), "", "nothing loaded");
    let src = "<< /Size [8 8] /Duration 2 /FPS 10 >> animation
               /scene { /hover signal pop /click eventcount pop /title () textsignal pop
                        /build signal 100 div 0 0 setrgbcolor 0 0 8 8 rectfill } def";
    assert_eq!(h.load(src, opts(1.0)), 0, "{}", h.error());
    assert_eq!(reads(), "", "nothing rendered yet");
    assert_eq!(h.render(0.5), 0, "{}", h.error());
    assert_eq!(
        reads(),
        r#"{"time":false,"signals":["build","hover"],"events":["click"],"texts":["title"],"complete":true}"#
    );
    // A frame that reads the clock and a pointer signal.
    assert_eq!(h.load(BAR, opts(1.0)), 0);
    assert_eq!(reads(), "", "cleared by a load");
    assert_eq!(h.render(0.5), 0);
    assert_eq!(
        reads(),
        r#"{"time":true,"signals":["mousex"],"events":[],"texts":[],"complete":true}"#
    );
    // A failed frame drew nothing; nor does an unloaded movie.
    assert_eq!(
        h.load(
            "<< /Size [8 8] >> animation /scene { nosuchword } def",
            opts(1.0)
        ),
        0
    );
    assert_eq!(h.render(0.0), 1);
    assert_eq!(reads(), "");
    assert_eq!(h.load(BAR, opts(1.0)), 0);
    assert_eq!(h.render(0.5), 0);
    assert_ne!(reads(), "");
    // SAFETY: a live handle.
    assert_eq!(unsafe { psanim_unload(h.0) }, 0);
    assert_eq!(reads(), "", "unloaded");
    // SAFETY: a null handle is allowed.
    assert_eq!(s(unsafe { psanim_frame_reads(std::ptr::null_mut()) }), "");
}

#[test]
fn hits_name_the_regions_of_the_picture_held() {
    let h = H::new();
    // SAFETY: a live handle.
    let hits = |x: f64, y: f64| s(unsafe { psanim_hits(h.0, x, y) });
    assert_eq!(hits(5.0, 5.0), "[]", "nothing loaded");
    // `a"b` under `top` where they overlap; at scale 2, canvas units in.
    let src = r#"<< /Size [40 20] /Duration 2 /FPS 10 >> animation
               /r { 4 2 roll moveto 1 index 0 rlineto 0 exch rlineto neg 0 rlineto closepath } def
               /scene { 2 2 20 10 r (a"b) cvn hitregion fill
                        now 1 lt { 15 5 20 10 r /top hitregion fill } if
                        now 1.5 ge { nosuchword } if } def"#;
    assert_eq!(h.load(src, opts(2.0)), 0, "{}", h.error());
    assert_eq!(hits(5.0, 5.0), "[]", "nothing rendered yet");
    assert_eq!(h.render(0.5), 0, "{}", h.error());
    assert_eq!(hits(5.0, 5.0), r#"["a\"b"]"#);
    assert_eq!(hits(18.0, 8.0), r#"["top","a\"b"]"#);
    assert_eq!(hits(38.0, 18.0), "[]");
    // The next frame's regions are its own.
    assert_eq!(h.render(1.2), 0, "{}", h.error());
    assert_eq!(hits(18.0, 8.0), r#"["a\"b"]"#);
    // A failed frame has none; nor does an unloaded movie.
    assert_eq!(h.render(1.6), 1);
    assert_eq!(hits(5.0, 5.0), "[]");
    // SAFETY: a live handle.
    assert_eq!(unsafe { psanim_unload(h.0) }, 0);
    assert_eq!(hits(5.0, 5.0), "[]", "unloaded");
    // SAFETY: a null handle is allowed.
    assert_eq!(
        s(unsafe { psanim_hits(std::ptr::null_mut(), 5.0, 5.0) }),
        "[]"
    );
}

#[test]
fn sounds_are_the_last_frames_and_a_failed_frame_keeps_them() {
    let h = H::new();
    // SAFETY: a live handle.
    let sounds = || s(unsafe { psanim_sounds(h.0) });
    assert_eq!(sounds(), "[]", "nothing loaded");
    // Sounds on ticks 2 and 4; tick 4 fails while /boom is set.
    let src = "<< /Size [8 8] /Duration 2 /FPS 10 >> animation
               /step { stepnow 2 eq { /tick << /Gain 0.5 >> sound } if
                       stepnow 4 eq { /thud sound /boom signal 0 gt { nosuchword } if } if } def
               /scene { } def";
    assert_eq!(h.load(src, opts(1.0)), 0, "{}", h.error());
    assert_eq!(sounds(), "[]", "nothing rendered yet");
    assert_eq!(h.render(0.0), 0, "{}", h.error());
    assert_eq!(sounds(), "[]");
    assert_eq!(h.render(0.35), 0, "{}", h.error());
    assert_eq!(
        sounds(),
        r#"[{"catchup":false,"name":"tick","opts":{"Gain":0.5},"t":0.2}]"#
    );
    assert_eq!(h.render(0.35), 0);
    assert_eq!(sounds(), "[]", "taken once");
    // SAFETY: a live handle and a C string.
    assert_eq!(unsafe { psanim_set_signal(h.0, c"boom".as_ptr(), 1.0) }, 0);
    assert_eq!(h.render(0.55), 1, "tick 4 fails");
    assert_eq!(sounds(), "[]");
    // SAFETY: as above.
    assert_eq!(unsafe { psanim_set_signal(h.0, c"boom".as_ptr(), 0.0) }, 0);
    assert_eq!(h.render(0.55), 0, "{}", h.error());
    // Ticks 0 to 3 ran again from the checkpoint: tick 2's sound is
    // catch-up; tick 4's is new.
    let got = sounds();
    assert!(
        got.contains(r#"{"catchup":true,"name":"tick","opts":{"Gain":0.5},"t":0.2}"#)
            && got.contains(r#"{"catchup":false,"name":"thud","opts":{},"t":0.4}"#),
        "{got}"
    );
    // SAFETY: a live handle.
    assert_eq!(unsafe { psanim_unload(h.0) }, 0);
    assert_eq!(sounds(), "[]", "unloaded");
    // SAFETY: a null handle is allowed.
    assert_eq!(s(unsafe { psanim_sounds(std::ptr::null_mut()) }), "[]");
}

#[test]
fn text_signals_reach_the_program_as_data_and_wake_a_sleeping_frame() {
    let h = H::new();
    let src = "<< /Size [8 8] /Duration 2 /FPS 10 >> animation
               /scene { /title (none) textsignal dup print
                        length 30 div 0 0 setrgbcolor 0 0 8 8 rectfill } def";
    assert_eq!(h.load(src, opts(1.0)), 0, "{}", h.error());
    let name = c("title");
    // SAFETY: a live handle; the strings live to the end of the test.
    let set = |t: Option<&CStr>| unsafe {
        psanim_set_text(h.0, name.as_ptr(), t.map_or(std::ptr::null(), CStr::as_ptr))
    };
    // SAFETY: a live handle.
    let printed = || s(unsafe { psanim_output(h.0) });
    // SAFETY: a live handle.
    let unchanged = |t: f64| unsafe { psanim_unchanged(h.0, t) };
    assert_eq!(h.render(0.0), 0, "{}", h.error());
    assert_eq!(printed(), "none", "the default when none is set");
    let none = h.pixels();
    // Text that would run as PostScript is only shown.
    let code = c("(x) == quit } {");
    assert_eq!(set(Some(&code)), 0);
    assert_eq!(unchanged(0.5), 0, "a new text wakes the frame");
    assert_eq!(h.render(0.5), 0, "{}", h.error());
    assert_eq!(printed(), "(x) == quit } {");
    assert_eq!(set(Some(&code)), 0);
    assert_eq!(unchanged(1.0), 1, "the same text again sleeps");
    // UTF-8 kept, cut to 256 bytes at a character.
    let long = c(&format!("{}é", "a".repeat(255)));
    assert_eq!(set(Some(&long)), 0);
    assert_eq!(h.render(1.0), 0, "{}", h.error());
    assert_eq!(printed(), "a".repeat(255));
    let accents = c("Grüße 👋");
    assert_eq!(set(Some(&accents)), 0);
    assert_eq!(h.render(1.0), 0);
    assert_eq!(printed(), "Grüße 👋");
    // Null forgets it: the default again.
    assert_eq!(set(None), 0);
    assert_eq!(unchanged(1.0), 0);
    assert_eq!(h.render(1.0), 0);
    assert_eq!(printed(), "none");
    assert_eq!(h.pixels(), none);
    // Not UTF-8, or no name: an argument error, and nothing changes.
    let bad = CString::new(vec![0xffu8, 0x41]).unwrap();
    assert_eq!(set(Some(&bad)), 1);
    assert!(h.error().contains("not UTF-8"), "{}", h.error());
    // SAFETY: a live handle; a null name is allowed and refused.
    assert_eq!(
        unsafe { psanim_set_text(h.0, std::ptr::null(), code.as_ptr()) },
        1
    );
    assert_eq!(unchanged(1.0), 1, "the refused calls changed nothing");
    // SAFETY: a null handle is allowed.
    assert_eq!(
        unsafe { psanim_set_text(std::ptr::null_mut(), name.as_ptr(), code.as_ptr()) },
        -1
    );
}
