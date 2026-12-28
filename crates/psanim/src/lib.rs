//! psanim: programmable animation in PostScript.
//!
//! An animation is a PostScript program that declares a movie and defines a
//! `scene` procedure. psanim runs the program on the PSCat interpreter and
//! calls `scene` once per frame with the clock set; the program reads the
//! time with `now` and draws with everything PostScript and PSCat's
//! libraries have.
//!
//! ```
//! use psanim::{Movie, Options};
//!
//! let source = r#"
//!     << /Size [320 180] /Duration 2 /FPS 24 >> animation
//!     /scene {
//!         160 90 translate
//!         now 90 mul rotate
//!         0.9 0.3 0.1 setrgbcolor
//!         -40 -40 80 80 rectfill
//!     } def
//! "#;
//! let mut movie = Movie::load(source, &Options::default())?;
//! assert_eq!(movie.meta().frames, 48);
//! // Any frame, in any order: a frame depends on its time alone.
//! let late = movie.render_frame(40)?.premultiplied.to_vec();
//! let early = movie.render_frame(3)?.premultiplied.to_vec();
//! assert_ne!(late, early);
//! assert_eq!(movie.render_frame(40)?.premultiplied, &late[..]);
//! # Ok::<(), psanim::Error>(())
//! ```
//!
//! # What is here
//!
//! - [`Movie`] loads a program and renders frames; [`Options`] is what a
//!   host can override; [`Meta`] is what the movie turned out to be.
//! - [`api`] is the animation vocabulary as data, the reference's source.
//! - [`audio`] is the audio contract: the signal names and scales every
//!   producer of sound signals gives a movie.
//! - [`voice`] makes the built-in voices' samples (`thud`, `tone`, ...),
//!   the same to the bit everywhere, for a host to schedule and mix. It
//!   decodes, analyses and plays nothing.
//! - [`render`] renders ranges of frames on several threads.
//! - [`sheet`] lays frames out as a contact sheet.
//! - [`raster`], [`ease`], [`pathmath`], [`plane`] and [`signals`] are the pure
//!   building blocks, usable on their own.
//!
//! The crate has no platform dependencies beyond the PSCat library: it
//! does not spawn processes, encode video, or (except for [`render`]'s
//! threads) need an operating system. Video encoding lives in the `psanim`
//! command-line tool; the browser build is `psanim-wasm`.

#![allow(clippy::result_large_err)] // errors are the cold path; a rich one beats a boxed one

pub mod api;
pub mod audio;
pub mod ca;
pub mod catalog;
pub mod code;
mod contours;
mod ctx;
pub mod ease;
pub mod embedded;
mod engine;
mod error;
mod groups;
mod keystops;
mod layercache;
mod listen;
pub mod motion;
mod ops;
mod options;
mod optnotes;
mod pace;
mod paint;
mod param;
mod particles;
pub mod pathmath;
pub mod physics;
pub mod plane;
pub mod playlist;
mod publish;
pub mod raster;
mod reads;
mod redefined;
#[cfg(not(target_arch = "wasm32"))]
pub mod render;
pub mod sheet;
mod short;
pub mod signals;
mod silent;
mod soft;
pub mod sound;
pub mod terminal;
mod vocab;
pub mod voice;

pub use catalog::CATALOG;
pub use engine::{
    Beat, Budget, DrawnText, Frame, LAYER_CACHE_BUDGET, LayerCacheStats, Meta, Mode, MotionBlur,
    Movie, Options, PREAMBLE_WARN_SECONDS, PRELUDE, Printed, Scale, StringSnapshot,
};
pub use error::{Error, Phase, TraceLine};
pub use ops::TRANSITIONS;
pub use param::{Param, ParamError};
pub use reads::FrameReads;
pub use signals::{Signals, TextTrack};
pub use silent::SilentTrack;
pub use sound::{Cue, Sound, SoundOpts, Sounds};
pub use vocab::{LIBRARIES, pixel_faces};

/// Make the native operator `name` panic when called on this thread
/// (`None`: none), to test a host's handling of an engine panic. Only in a
/// build with the hidden `test-panic` feature, which is for tests.
#[cfg(feature = "test-panic")]
#[doc(hidden)]
pub fn test_panic_in(name: Option<&str>) {
    ops::test_panic::set(name);
}

/// The PSCat types that appear in this crate's API, re-exported so a host
/// needs only one dependency.
pub use pscat::{Limits, Page};

/// `page` encoded as PNG, the way every psanim PNG is written: pixels only,
/// no text chunks. PSCat's own [`Page::to_png`] adds `Software = pscat
/// X.Y.Z` (PSCat 0.8.0), which would make the same picture's bytes change
/// with every PSCat version; psanim leaves it out, so byte-identical files
/// still mean an unchanged picture across a PSCat upgrade.
pub fn encode_png(page: &Page) -> std::io::Result<Vec<u8>> {
    page.to_png_with(&pscat::Metadata::none())
}
