//! The process-wide bound on busy and abandoned worker threads. A test
//! binary of its own, since it fills that bound for the whole process.

use std::ffi::{CStr, CString};
use std::sync::Arc;
use std::time::{Duration, Instant};

use psanim_ffi::*;

const BAR: &str = "<< /Size [8 8] /Duration 2 >> animation /scene { 0 0 8 8 rectfill } def";

fn load(h: *mut PsanimMovie) -> i32 {
    let src = CString::new(BAR).unwrap();
    // SAFETY: a live handle and string; null options are the defaults.
    unsafe { psanim_load(h, src.as_ptr(), std::ptr::null()) }
}

fn error(h: *mut PsanimMovie) -> String {
    // SAFETY: a live handle.
    unsafe { CStr::from_ptr(psanim_error(h)) }
        .to_string_lossy()
        .into_owned()
}

#[test]
fn abandoned_threads_never_pass_the_bound() {
    let extra = 16;
    let n = MAX_BUSY_THREADS + extra;
    // Every handle loaded before any call runs late: the bound must hold
    // for renders on movies already loaded, not only for loads.
    let hs: Vec<usize> = (0..=n)
        .map(|_| {
            let h = psanim_new();
            assert!(!h.is_null());
            assert_eq!(load(h), 0, "{}", error(h));
            h as usize
        })
        .collect();

    // Concurrent: n calls at once, each stuck past its budget at a gate
    // that stays shut until the end, so no place is given back meanwhile
    // and the counts do not depend on timing.
    let gate = Arc::new(testing::Gate::default());
    let results: Vec<&str> = std::thread::scope(|scope| {
        let joins: Vec<_> = hs[..n]
            .iter()
            .map(|&h| {
                let gate = gate.clone();
                scope.spawn(move || {
                    // SAFETY: a live handle, used by this thread alone.
                    unsafe {
                        testing::stall(h as *mut PsanimMovie, Duration::from_millis(100), gate)
                    }
                })
            })
            .collect();
        joins.into_iter().map(|j| j.join().unwrap()).collect()
    });
    let count = |what: &str| results.iter().filter(|r| **r == what).count();
    assert_eq!(count("timeout"), MAX_BUSY_THREADS, "{results:?}");
    assert_eq!(count("busy"), extra, "{results:?}");
    assert_eq!(psanim_stuck_threads(), MAX_BUSY_THREADS);

    // Sequential, at the bound: a render on a loaded movie and a load are
    // refused without running.
    let last = hs[n] as *mut PsanimMovie;
    // SAFETY: a live handle.
    assert_eq!(unsafe { psanim_render(last, 0.5) }, 1);
    assert!(error(last).contains("\"kind\":\"busy\""), "{}", error(last));
    assert_eq!(load(last), 1);
    assert!(error(last).contains("\"kind\":\"busy\""), "{}", error(last));
    // A refused load starts no thread: the first retired the handle's
    // worker, and a retry loop at the bound does not start one to retire
    // again.
    let started = testing::workers_started();
    for _ in 0..8 {
        assert_eq!(load(last), 1);
        assert!(error(last).contains("\"kind\":\"busy\""), "{}", error(last));
    }
    assert_eq!(
        testing::workers_started(),
        started,
        "a refused load started a thread"
    );
    // The refused load left no movie behind: nothing renders, and
    // unloading has nothing to do.
    // SAFETY: a live handle.
    unsafe {
        assert_eq!(psanim_render(last, 0.5), 1);
        assert!(error(last).contains("nomovie"), "{}", error(last));
        assert_eq!(psanim_unload(last), 0);
    }
    // An unload at the bound still drops the movie (a handle whose stall
    // was refused still has its movie loaded).
    let refused = results.iter().position(|r| *r == "busy").unwrap();
    let other = hs[refused] as *mut PsanimMovie;
    // SAFETY: a live handle.
    unsafe {
        assert_eq!(psanim_unload(other), 0, "{}", error(other));
        assert_eq!(psanim_render(other, 0.5), 1);
        assert!(error(other).contains("nomovie"), "{}", error(other));
    }
    assert_eq!(psanim_stuck_threads(), MAX_BUSY_THREADS);

    // Open the gate: as the abandoned threads end, their places come back.
    gate.open();
    let t1 = Instant::now();
    while psanim_stuck_threads() > 0 && t1.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(psanim_stuck_threads(), 0);
    assert_eq!(load(last), 0, "{}", error(last));
    // SAFETY: a live handle.
    assert_eq!(unsafe { psanim_render(last, 0.5) }, 0, "{}", error(last));
    for h in hs {
        // SAFETY: live handles, not used after.
        unsafe { psanim_close(h as *mut PsanimMovie) };
    }
}
