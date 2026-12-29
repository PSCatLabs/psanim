//! What a film may use before it is stopped, where one budget covers several
//! runs of the interpreter (#868). In a test binary of its own: a memory cap
//! counts the heap of the whole process.

use psanim::{Budget, Limits, Movie, Options};

#[global_allocator]
static ALLOC: pscat::TrackingAllocator = pscat::TrackingAllocator;

/// One test at a time: they share the process whose heap one of them counts.
static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn within(setup: Limits, frame: Limits) -> Options {
    Options {
        budget: Budget { setup, frame },
        ..Options::default()
    }
}

/// `turns` of a loop in setup, as many in /Publish.
fn publishing(turns: u32) -> String {
    format!(
        "<< /Size [8 8] /Duration 1 /FPS 1
           /Publish {{ {turns} {{ }} repeat << /T 1 >> }} >> animation
         {turns} {{ }} repeat
         /scene {{ }} def"
    )
}

/// /Publish is run for the film itself when its setup ends, on what setup
/// left of its steps.
#[test]
fn publish_gets_what_setup_left() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let steps = |n| Limits::none().with_max_steps(n);
    let Err(e) = Movie::load(
        &publishing(100_000),
        &within(steps(150_000), Limits::none()),
    ) else {
        panic!("setup and /Publish took 200,000 steps of 150,000")
    };
    assert_eq!((&*e.kind, e.limit), ("limitexceeded", Some("steps")), "{e}");
    assert_eq!(e.phase, psanim::Phase::Setup);
    let mut m = Movie::load(&publishing(100_000), &within(steps(210_000), steps(1_000))).unwrap();
    m.render_frame(0).unwrap();
}

/// And within one count of the interpreter's own memory, which PSCat begins
/// again when its limits change: what setup holds still counts.
#[test]
fn publish_keeps_the_count_of_the_interpreters_memory() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    // 50 arrays, over 100 MB, in setup, and as many in /Publish.
    let fill = |name| format!("/{name} 50 array def 0 1 49 {{ {name} exch 60000 array put }} for");
    let src = format!(
        "<< /Size [8 8] /Duration 1 /FPS 1 /Publish {{ {} << /T 1 >> }} >> animation
         {} /scene {{ }} def",
        fill("b"),
        fill("a")
    );
    let all = {
        let before = pscat::memtrack::live_bytes();
        let _held = Movie::load(&src, &Options::default()).unwrap();
        pscat::memtrack::live_bytes() - before
    };
    let holding = |cap| {
        let mut setup = Limits::none().with_max_steps(1_000_000_000);
        setup.max_interp_memory = Some(cap);
        within(setup, Limits::none())
    };
    assert!(Movie::load(&src, &holding(all * 3 / 2)).is_ok());
    let Err(e) = Movie::load(&src, &holding(all * 3 / 4)) else {
        panic!("a film that holds {all} bytes loaded within three quarters of them")
    };
    assert_eq!(
        (&*e.kind, e.limit),
        ("limitexceeded", Some("memory")),
        "{e}"
    );
}

/// The samples of a blurred frame share its steps, and its heap is counted
/// from one level all the same: the third sample here is past the cap, and
/// counted from what the second one held it would not be.
#[test]
fn a_blurred_frame_keeps_one_count_of_its_memory() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let src = "<< /Size [8 8] /Duration 1 /FPS 1 /MotionBlur 4 /Shutter 1 >> animation
        /scene {
          /kept 200 array def
          0 1 now 4 mul floor 1 add 25 mul 1 sub cvi { kept exch 60000 array put } for
        } def";
    let one = {
        let mut m = Movie::load(&src.replace("/MotionBlur 4", ""), &Options::default()).unwrap();
        let before = pscat::memtrack::live_bytes();
        m.render_frame(0).unwrap();
        pscat::memtrack::live_bytes() - before
    };
    // Sample 3 is past it; counted from what sample 2 held, none is.
    let frame = Limits::none()
        .with_max_steps(1_000_000_000)
        .with_max_memory(one * 5 / 2);
    let mut m = Movie::load(src, &within(Limits::none(), frame)).unwrap();
    let Err(e) = m.render_frame(0) else {
        panic!("samples of 1, 2, 3 and 4 times {one} bytes passed a cap of 2.5 times it")
    };
    assert_eq!(
        (&*e.kind, e.limit),
        ("limitexceeded", Some("memory")),
        "{e}"
    );
}
