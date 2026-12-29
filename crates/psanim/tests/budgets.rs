//! What a film may use before it is stopped, where one budget covers several
//! runs of the interpreter (#868). In a test binary of its own: a memory cap
//! counts the heap of the whole process.

use psanim::{Budget, Limits, Movie, Options};

#[global_allocator]
static ALLOC: pscat::TrackingAllocator = pscat::TrackingAllocator;

fn load(src: &str, setup: Limits, frame: Limits) -> Result<Movie, psanim::Error> {
    let options = Options {
        budget: Budget { setup, frame },
        ..Options::default()
    };
    Movie::load(src, &options)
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
    let steps = |n| Limits::none().with_max_steps(n);
    let Err(e) = load(&publishing(100_000), steps(150_000), Limits::none()) else {
        panic!("setup and /Publish took 200,000 steps of 150,000")
    };
    assert_eq!((&*e.kind, e.limit), ("limitexceeded", Some("steps")), "{e}");
    assert_eq!(e.phase, psanim::Phase::Setup);
    let mut m = load(&publishing(100_000), steps(210_000), steps(1_000)).unwrap();
    m.render_frame(0).unwrap();
}

/// The samples of a blurred frame share its steps, and its heap is counted
/// from one level all the same: the second sample here is past the cap, and
/// counted from what the first one held it would not be.
#[test]
fn a_blurred_frame_keeps_one_count_of_its_memory() {
    let src = "<< /Size [8 8] /Duration 1 /FPS 1 /MotionBlur 4 /Shutter 1 >> animation
        /scene {
          /kept 200 array def
          0 1 now 4 mul floor 1 add 25 mul 1 sub cvi { kept exch 60000 array put } for
        } def";
    let one = {
        let before = pscat::memtrack::live_bytes();
        let mut m = load(
            &src.replace("/MotionBlur 4", ""),
            Limits::none(),
            Limits::none(),
        )
        .unwrap();
        m.render_frame(0).unwrap();
        pscat::memtrack::live_bytes() - before
    };
    let frame = Limits::none()
        .with_max_steps(1_000_000_000)
        .with_max_memory(one + one / 2);
    let mut m = load(src, Limits::none(), frame).unwrap();
    let Err(e) = m.render_frame(0) else {
        panic!("samples of 1, 2, 3 and 4 times {one} bytes passed a cap of 1.5 times it")
    };
    assert_eq!(
        (&*e.kind, e.limit),
        ("limitexceeded", Some("memory")),
        "{e}"
    );
}
