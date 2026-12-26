//! What a frame read of its inputs, so a live host can skip a frame that
//! would come out the same as the last one (issue #78, "true sleep").
//!
//! A frame of a pure movie is a function of the moment it draws and of the
//! host's inputs: signals and event tracks. psanim owns every word that
//! reads them, so it records the reads as they happen:
//!
//! - **The clock.** Every read of the moment (`now`, `progress`,
//!   `globaltime`, `frame`, `stepnow`, a scope that decides by the time
//!   what runs, a component's clock, `signaltime`, `realtime`) passes
//!   through an accessor of [`Ctx`] that sets one flag. A frame that set it
//!   changes whenever the time does. Opening a scope that only shifts the
//!   clock (`delayed`, `looped`, ...) is not a read; reading inside it is.
//!   Under `attime` and `timewindow` the time is given, and reading it is
//!   not a read of the clock (#181).
//! - **Windows.** `during`, `after` and `before` at the top of the movie's
//!   scene keep only whether their window is open: a probe.
//! - **The inputs.** Each `signal`, `signalfloor`, `signalago`, `signalat`, `signalseries`,
//!   `signalbetween`, `signalbank`, `sinceevent`, `eventcount`,
//!   `eventtime`, the tempo words on an event track,
//!   `hassignal` and `textsignal` is kept as
//!   a probe with the answer it gave. Asking again later, against the
//!   signals and events as they are then and at the new time, says whether
//!   the frame would see anything different: `/build signal` on a held value
//!   answers the same at any time, `/click eventcount` until a click lands,
//!   `/cpu 1 signalago` on a recorded track not once time moves.
//! - **Placing a component.** At the top of the movie's scene, `place`
//!   keeps only whether the instance is drawn at all (before its `/At`,
//!   past its end): a probe like the others. Its time is the component's
//!   own clock, and the component's reads of that clock are what count, so
//!   a still instance lets the frame sleep. Inside a time scope or another
//!   component, placing is a read of the clock.
//!
//! A frame that read no clock (or promised with `steadyfor` that its
//! picture holds for a while, and is asked within it) and whose probes all
//! answer as before draws the same picture (for a stateful or persistent movie, also at the same
//! number of ticks). Anything unknown counts as a change: a log past its
//! size, a failed frame, a frame not drawn yet.
//!
//! What a stateful or persistent movie's ticks read (its `step`, and a
//! persistent movie's painting) is not kept: the ticks ran at their own
//! times and their result stays, so a frame at the same number of ticks
//! runs none of them again. Only the drawing of the frame itself counts.
//!
//! One exception (#358): a stateful movie's step can promise with
//! `stepsettled` that the ticks after it change nothing the scene shows
//! while what that tick read of the inputs answers the same (a physics
//! world at rest). Then the reads of the tick the frame shows are kept,
//! and a frame at a later tick is unchanged when they answer as before at
//! the time of every tick since (an input that moved and came back between
//! two frames was read by a tick in between) and the drawing's own reads
//! do. The engine honours
//! the promise only once two frames drawn under it at different ticks
//! came out pixel for pixel the same, so a step that promises while its
//! picture still moves does not sleep. Nothing is skipped when it wakes:
//! the frame drawn then runs every tick up to its time.
//!
//! [`Ctx`]: crate::ctx::Ctx

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use crate::audio;
use crate::ctx::last_step_at;
use crate::engine::{Meta, Mode};
use crate::listen::{self, BeatRule, PeakRule, PhaseRule};
use crate::pace::{Beat, BeatOf};
use crate::signals::Signals;

/// The most input reads one frame keeps. A frame past it is never called
/// unchanged (a program reading a signal in a loop pays a render a frame,
/// as it did before).
pub(crate) const MAX_PROBES: usize = 4096;

/// The most numbers the kept reads of one frame hold in all (a series or
/// a bank keeps every reading, to be compared exactly): past it, as past
/// [`MAX_PROBES`], the frame is never called unchanged.
const MAX_VALUES: usize = 1 << 20;

/// One read of the host's inputs.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Probe {
    /// `/name signal`: the value at the moment.
    Signal(String),
    /// `/name dt signalago`.
    Ago(String, f64),
    /// `/name step signalfloor`: the value at the moment, rounded down to a
    /// multiple of step (positive), so the read changes only when that does.
    Floor(String, f64),
    /// `/name step lo hi signalclamp`: the value at the moment, its part
    /// past the last multiple of step held between lo and hi (`0 <= lo <=
    /// hi <= step`), so the read is exact inside that window of each step
    /// and still outside it (#420).
    Clamp(String, f64, f64, f64),
    /// `/name t signalat`: a fixed time, so only the track matters.
    At(String, f64),
    /// `/name span n signalseries`.
    Series(String, f64, usize),
    /// `/name t0 t1 n signalbetween`: fixed times, so only the track matters.
    Between(String, f64, f64, usize),
    /// `/name sinceevent`.
    Since(String),
    /// `/name eventcount`.
    Count(String),
    /// `/name k eventtime`: a fixed event, so only the track matters.
    EventTime(String, i64),
    /// `countnow`, `kick` or one `counts` on an event track (`/name tempo`),
    /// and the seconds a beat lasts where the track does not say.
    Tempo(String, f64, BeatOf),
    /// `/name hassignal`.
    Has(String),
    /// `/prefix n signalbank`: `prefix.0` to `prefix.(n-1)` at the moment.
    Bank(String, usize),
    /// `/name default textsignal`: the host's text, if it set one.
    Text(String),
    /// pkaudio's beats under a rule (`audiobeats`, `sinceaudiobeat`,
    /// `beatpulse`): what of them the word gives.
    Beat(BeatRule, BeatRead),
    /// pkaudio's `onsetpulse`: a light on each onset fading over d seconds.
    OnsetPulse(f64),
    /// pkaudio's `audioquiet`: gate and hold.
    Quiet(f64, f64),
    /// pkaudio's `audiophase`: the integral of a signal under a rule, now
    /// or (`audiophaseat`) at a movie time, no later than now.
    Phase(String, PhaseRule, Option<f64>),
    /// pkaudio's `quietsince`: the gate.
    QuietSince(f64),
    /// Where pkaudio's `windphase` stops in a quiet: gate and hold.
    QuietStop(f64, f64),
    /// pkaudio's `audiorise`: gate, hold and the seconds it rises over.
    Rise(f64, f64, f64),
    /// pkaudio's `bandgains`: n bands, their peaks' rule, the most lift
    /// and how even, now or (`bandgainsat`) at a movie time, no later than
    /// now.
    Gains(usize, PeakRule, f64, f64, Option<f64>),
    /// `during`, `after` or `before` at the top of the movie's scene:
    /// whether the movie's clock is in `[a, b)` (the bounds as bits, so a
    /// NaN bound compares as itself; `after` has no end, `before` no
    /// start).
    Window(u64, u64),
    /// `place` at the top of the movie's scene: whether the instance is
    /// drawn at all (its time is its own to read, and reading it counts).
    Place(Placing),
}

/// What decides whether `place` draws an instance at the moment: its
/// `/At`, `/Speed`, length, `/Before` and `/After`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placing {
    pub at: f64,
    pub speed: f64,
    pub dur: f64,
    /// `/Before /hold` (anything else hides).
    pub hold_before: bool,
    pub after: PlaceEnd,
}

/// `place`'s `/After`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PlaceEnd {
    Hide,
    Hold,
    Loop,
    /// Past its end, drawn at its time as it runs on, as a live host runs
    /// a movie's clock past its duration.
    Run,
}

/// Where a placed instance is at a moment (`place`'s own rule, and the
/// one its probe asks again).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PlacePhase {
    /// Not drawn.
    Hidden,
    /// Drawn at the time as it is.
    Live,
    /// Past its end, looping: drawn at the time wrapped into its length.
    Looped,
    /// Past its end, held on its last frame.
    Held,
}

impl Placing {
    /// The instance's time when the placing scope's clock reads `now`
    /// (held at 0 before its start under `/Before /hold`), and its phase.
    pub(crate) fn phase(&self, now: f64) -> (f64, PlacePhase) {
        let mut t = (now - self.at) * self.speed;
        let mut live = true;
        if t < 0.0 {
            if self.hold_before {
                t = 0.0;
            } else {
                live = false;
            }
        }
        let mut phase = PlacePhase::Live;
        if t >= self.dur {
            match self.after {
                PlaceEnd::Loop => phase = PlacePhase::Looped,
                PlaceEnd::Hold => phase = PlacePhase::Held,
                PlaceEnd::Hide => live = false,
                PlaceEnd::Run => {}
            }
        }
        (t, if live { phase } else { PlacePhase::Hidden })
    }
}

/// What a pkaudio beat word reads of the beats.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum BeatRead {
    /// How many so far.
    Count,
    /// Seconds since the last (a million when none).
    Since,
    /// A light that is 1 on a beat and fades to 0 over these seconds:
    /// steady at 0 between beats, so a frame that reads it can sleep.
    Pulse(f64),
    /// The tempo in beats a minute (0 when none is followed).
    Tempo,
    /// How far through the beat (0 to 1; 0 when no tempo is followed).
    Through,
    /// The time of the nth most recent beat (a million before 0 when not known).
    Time(usize),
}

/// What a probe answered.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Answer {
    Real(f64),
    Int(i64),
    Bool(bool),
    Reals(Vec<f64>),
    /// A text signal, or none.
    Text(Option<String>),
}

impl Answer {
    /// Whether the program saw exactly the same thing: compared bit for
    /// bit (a NaN equals itself, -0 is not 0), every reading of a series.
    fn same(&self, other: &Answer) -> bool {
        match (self, other) {
            (Answer::Real(a), Answer::Real(b)) => a.to_bits() == b.to_bits(),
            (Answer::Int(a), Answer::Int(b)) => a == b,
            (Answer::Bool(a), Answer::Bool(b)) => a == b,
            (Answer::Reals(a), Answer::Reals(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
            }
            (Answer::Text(a), Answer::Text(b)) => a == b,
            _ => false,
        }
    }

    /// How many numbers it holds.
    fn values(&self) -> usize {
        match self {
            Answer::Reals(vs) => vs.len(),
            _ => 1,
        }
    }

    fn hash_into(&self, h: &mut impl Hasher) {
        match self {
            Answer::Real(v) => v.to_bits().hash(h),
            Answer::Int(n) => n.hash(h),
            Answer::Bool(b) => b.hash(h),
            Answer::Reals(vs) => {
                vs.len().hash(h);
                for v in vs {
                    v.to_bits().hash(h);
                }
            }
            Answer::Text(t) => t.hash(h),
        }
    }
}

impl Probe {
    /// Whether it reads the sound: an `audio.*` signal or event track, by
    /// name or through a word of pkaudio.
    fn of_song(&self) -> bool {
        match self {
            Probe::Signal(name)
            | Probe::Ago(name, _)
            | Probe::Floor(name, _)
            | Probe::Clamp(name, ..)
            | Probe::At(name, _)
            | Probe::Series(name, ..)
            | Probe::Between(name, ..)
            | Probe::Since(name)
            | Probe::Count(name)
            | Probe::EventTime(name, _)
            | Probe::Tempo(name, ..)
            | Probe::Has(name)
            | Probe::Text(name) => name.starts_with("audio."),
            // The bank `audio` is `audio.0` and on.
            Probe::Bank(prefix, _) => prefix == "audio" || prefix.starts_with("audio."),
            // A signal that `audiophase` names is only one of those it reads.
            Probe::Phase(..)
            | Probe::Beat(..)
            | Probe::OnsetPulse(_)
            | Probe::Quiet(..)
            | Probe::QuietSince(_)
            | Probe::QuietStop(..)
            | Probe::Rise(..)
            | Probe::Gains(..) => true,
            Probe::Window(..) | Probe::Place(_) => false,
        }
    }

    /// Ask: what the word gives the program against `signals` when the
    /// movie's clock reads `g` (signals are read on the movie's own clock,
    /// inside components too). The words themselves call this, so a later
    /// asking computes exactly what they would.
    pub(crate) fn ask(&self, signals: &Signals, g: f64) -> Answer {
        match self {
            Probe::Signal(name) => Answer::Real(signals.value(name, g).unwrap_or(0.0)),
            Probe::Ago(name, dt) => Answer::Real(signals.value(name, g - dt).unwrap_or(0.0)),
            Probe::Floor(name, step) => {
                Answer::Real((signals.value(name, g).unwrap_or(0.0) / step).floor() * step)
            }
            Probe::Clamp(name, step, lo, hi) => {
                let v = signals.value(name, g).unwrap_or(0.0);
                let base = (v / step).floor() * step;
                // `clamp` panics on a NaN bound: a value that is not finite
                // is given as it is.
                if !base.is_finite() {
                    return Answer::Real(v);
                }
                Answer::Real(v.clamp(base + lo, base + hi))
            }
            Probe::At(name, t) => Answer::Real(signals.value(name, *t).unwrap_or(0.0)),
            Probe::Series(name, span, n) => Answer::Reals(
                signals
                    .series(name, g - span, g, *n)
                    .unwrap_or_else(|| vec![0.0; *n]),
            ),
            Probe::Between(name, t0, t1, n) => Answer::Reals(
                signals
                    .series(name, *t0, *t1, *n)
                    .unwrap_or_else(|| vec![0.0; *n]),
            ),
            // "Long ago" when there has been none, so decay formulas need no case.
            Probe::Since(name) => Answer::Real(signals.last_event(name, g).0.unwrap_or(1.0e6)),
            Probe::Count(name) => Answer::Int(signals.last_event(name, g).1 as i64),
            Probe::EventTime(name, k) => Answer::Real(signals.event_time(name, *k)),
            Probe::Tempo(name, beat, read) => Answer::Real(signals.beat_of(name, *beat, g, *read)),
            Probe::Has(name) => Answer::Bool(signals.data().tracks.contains_key(name)),
            Probe::Bank(prefix, n) => Answer::Reals(signals.bank(prefix, g, *n)),
            Probe::Text(name) => Answer::Text(signals.text(name, g).map(str::to_string)),
            Probe::Beat(rule, read) => {
                let b = listen::beats(signals, *rule, g);
                let since = b.last.map(|t| (g - t).max(0.0));
                match read {
                    BeatRead::Count => Answer::Int(b.count as i64),
                    BeatRead::Since => Answer::Real(since.unwrap_or(1.0e6)),
                    BeatRead::Pulse(d) => Answer::Real(listen::pulse(since, *d)),
                    BeatRead::Tempo => Answer::Real(listen::tempo(&b, g).map_or(0.0, |t| t.0)),
                    BeatRead::Through => Answer::Real(listen::tempo(&b, g).map_or(0.0, |t| t.1)),
                    BeatRead::Time(n) => {
                        Answer::Real(listen::beat_time(signals, *rule, g, *n).unwrap_or(-1.0e6))
                    }
                }
            }
            Probe::OnsetPulse(d) => {
                Answer::Real(listen::pulse(signals.last_event(audio::ONSET, g).0, *d))
            }
            Probe::Quiet(gate, hold) => Answer::Bool(listen::quiet(signals, *gate, *hold, g)),
            Probe::Phase(name, rule, at) => {
                let t = at.map_or(g, |t| t.min(g));
                Answer::Real(listen::phase(signals, name, *rule, t))
            }
            Probe::QuietSince(gate) => {
                Answer::Real(listen::quiet_since(signals, *gate, g).unwrap_or(-1.0e6))
            }
            Probe::QuietStop(gate, hold) => {
                let t = listen::quiet_stop(signals, *gate, *hold, g);
                Answer::Real(t.unwrap_or(-1.0e6 + hold))
            }
            Probe::Rise(gate, hold, d) => Answer::Real(listen::rise(signals, *gate, *hold, *d, g)),
            Probe::Gains(n, rule, lift, even, at) => {
                let t = at.map_or(g, |t| t.min(g));
                Answer::Reals(listen::band_gains(signals, *n, *rule, *lift, *even, t))
            }
            Probe::Window(a, b) => Answer::Bool(g >= f64::from_bits(*a) && g < f64::from_bits(*b)),
            Probe::Place(p) => Answer::Bool(p.phase(g).1 != PlacePhase::Hidden),
        }
    }

    /// Feed what tells this read from another into `h`: its kind, names
    /// and numbers (as bits), so that reads of one signal at many offsets
    /// do not share a bucket of the dedupe index.
    fn hash_into(&self, h: &mut impl Hasher) {
        std::mem::discriminant(self).hash(h);
        let bits = |h: &mut _, v: &f64| v.to_bits().hash(h);
        match self {
            Probe::Signal(n)
            | Probe::Since(n)
            | Probe::Count(n)
            | Probe::Has(n)
            | Probe::Text(n) => n.hash(h),
            Probe::Ago(n, v) | Probe::Floor(n, v) | Probe::At(n, v) => {
                n.hash(h);
                bits(h, v);
            }
            Probe::Series(n, v, k) => {
                n.hash(h);
                bits(h, v);
                k.hash(h);
            }
            Probe::Clamp(n, s, a, b) => {
                n.hash(h);
                bits(h, s);
                bits(h, a);
                bits(h, b);
            }
            Probe::Between(n, a, b, k) => {
                n.hash(h);
                bits(h, a);
                bits(h, b);
                k.hash(h);
            }
            Probe::Bank(n, k) => {
                n.hash(h);
                k.hash(h);
            }
            Probe::EventTime(n, k) => {
                n.hash(h);
                k.hash(h);
            }
            Probe::Tempo(n, beat, read) => {
                n.hash(h);
                bits(h, beat);
                std::mem::discriminant(read).hash(h);
            }
            Probe::Window(a, b) => {
                a.hash(h);
                b.hash(h);
            }
            Probe::OnsetPulse(d) | Probe::QuietSince(d) => bits(h, d),
            Probe::Quiet(a, b) | Probe::QuietStop(a, b) => {
                bits(h, a);
                bits(h, b);
            }
            Probe::Place(p) => {
                bits(h, &p.at);
                bits(h, &p.speed);
                bits(h, &p.dur);
            }
            // pkaudio's rules: rare, a few a frame; their text tells them apart.
            Probe::Beat(..) | Probe::Phase(..) | Probe::Gains(..) | Probe::Rise(..) => {
                format!("{self:?}").hash(h)
            }
        }
    }

    /// The inputs the read depends on: each name, and whether it is an
    /// event track. Each of pkaudio's beat words reads the onsets, the
    /// producer's beats, the bands (the tempo) and the level (an accent, a
    /// beat heard); `bandgains` the bands and the level. A text signal's
    /// name is not among them: `FrameReads` lists those as `texts`.
    fn names(&self) -> Vec<(&str, bool)> {
        match self {
            Probe::Signal(n)
            | Probe::Ago(n, _)
            | Probe::Floor(n, _)
            | Probe::Clamp(n, _, _, _)
            | Probe::At(n, _)
            | Probe::Series(n, _, _)
            | Probe::Between(n, _, _, _)
            | Probe::Has(n)
            | Probe::Bank(n, _)
            | Probe::Phase(n, _, _) => vec![(n, false)],
            Probe::Since(n) | Probe::Count(n) | Probe::EventTime(n, _) | Probe::Tempo(n, ..) => {
                vec![(n, true)]
            }
            Probe::Beat(..) => vec![
                (audio::ONSET, true),
                (audio::BEAT, true),
                (audio::BAND, false),
                (audio::LEVEL, false),
            ],
            Probe::OnsetPulse(_) => vec![(audio::ONSET, true)],
            Probe::Quiet(..) | Probe::QuietSince(_) | Probe::QuietStop(..) | Probe::Rise(..) => {
                vec![(audio::LEVEL, false)]
            }
            Probe::Gains(..) => vec![(audio::BAND, false), (audio::LEVEL, false)],
            Probe::Place(_) | Probe::Window(..) | Probe::Text(_) => Vec::new(),
        }
    }
}

/// What an answer that moves with the seconds counts them from. Inside a
/// promised steady window (`steadyfor`), and on a settled step, the read is
/// the same while this is, though the seconds have moved on.
#[derive(Clone, Debug, PartialEq)]
enum Since {
    /// `sinceevent`: the last event's time (its bits) and how many had
    /// landed by then.
    Event(Option<u64>, usize),
    /// `countnow` and `kick` on a track: the beat they are in, which one
    /// still to come changes too. (`counts` reads no clock.)
    Beat(Option<Beat>),
}

impl Since {
    /// What `probe`, asked at `g`, counts from; `None` for a probe whose
    /// answer is all there is to it.
    fn of(probe: &Probe, signals: &Signals, g: f64) -> Option<Since> {
        match probe {
            Probe::Since(name) => {
                let (at, n) = signals.last_event_at(name, g);
                Some(Since::Event(at.map(f64::to_bits), n))
            }
            Probe::Tempo(name, beat, read @ (BeatOf::Count | BeatOf::Kick)) => {
                Some(Since::Beat(signals.beat_at(name, *beat, g, *read)))
            }
            _ => None,
        }
    }
}

/// A probe with what it answered, and where in the frame it was asked.
#[derive(Clone, Debug)]
struct Entry {
    probe: Probe,
    /// The motion-blur sample's offset from the frame's time (0 without
    /// blur): the movie's clock read `time + offset` when it was asked.
    offset: f64,
    answer: Answer,
    /// For the reads whose answer moves with the seconds alone.
    since: Option<Since>,
}

/// The reads of the moment being drawn. Interior mutability, so the
/// accessors that read the clock through `&Ctx` can note it.
#[derive(Debug, Default)]
pub(crate) struct Reads {
    time: Cell<bool>,
    entries: RefCell<Vec<Entry>>,
    /// The kept entries by a hash of what they are (probe, offset and
    /// answer): a read already kept is not kept again.
    index: RefCell<HashMap<u64, Vec<usize>>>,
    /// How many numbers the kept answers hold.
    values: Cell<usize>,
    overflow: Cell<bool>,
    /// The blur sample being drawn: its offset from the frame's time.
    offset: Cell<f64>,
    /// The shortest `steadyfor` promise the blur sample being drawn made.
    sample_steady: Cell<Option<f64>>,
    /// The frame's promise so far: the shortest of its finished samples'
    /// (seconds after the frame's time during which its picture stays the
    /// same, given the same inputs), none once a sample made none.
    steady: Cell<Option<f64>>,
    /// How many blur samples have finished.
    samples: Cell<u32>,
    /// A blur sample has begun (`set_offset`).
    sampling: Cell<bool>,
    /// Every read of the clock or the inputs ever noted, never reset:
    /// `cachedlayer` compares it around a body to tell one that read either.
    seen: Cell<u64>,
    /// One of them read the sound (`audio.*`); never reset either.
    song: Cell<bool>,
}

impl Reads {
    /// Forget everything: a frame is about to be drawn.
    pub fn reset(&self) {
        self.time.set(false);
        self.entries.borrow_mut().clear();
        self.index.borrow_mut().clear();
        self.values.set(0);
        self.overflow.set(false);
        self.offset.set(0.0);
        self.sample_steady.set(None);
        self.steady.set(None);
        self.samples.set(0);
        self.sampling.set(false);
    }

    /// The sample being drawn is done: the frame keeps a promise only when
    /// every sample made one.
    fn end_sample(&self) {
        let mine = self.sample_steady.take();
        let n = self.samples.get();
        self.steady.set(match (n, mine, self.steady.get()) {
            (0, m, _) => m,
            (_, Some(m), Some(s)) => Some(m.min(s)),
            _ => None,
        });
        self.samples.set(n + 1);
    }

    /// The program promised that its picture holds for `d` more seconds
    /// (`steadyfor`); the shortest promise counts. Not a positive finite
    /// number: no promise, and none can be kept.
    pub fn promise_steady(&self, d: f64) {
        let d = if d.is_finite() && d > 0.0 { d } else { 0.0 };
        self.sample_steady
            .set(Some(self.sample_steady.get().map_or(d, |s| s.min(d))));
    }

    /// The next reads belong to the blur sample at `offset` seconds after
    /// the frame's time.
    pub fn set_offset(&self, offset: f64) {
        if self.sampling.replace(true) {
            self.end_sample();
        }
        self.offset.set(offset);
    }

    /// The program read the clock.
    pub fn note_time(&self) {
        self.time.set(true);
        self.seen.set(self.seen.get() + 1);
    }

    /// The program read the time of a scope whose time is given (`attime`):
    /// not a read of the clock, but one `cachedlayer` must see, since the
    /// body's picture follows that time.
    pub fn note_fixed_time(&self) {
        self.seen.set(self.seen.get() + 1);
    }

    /// How many reads of the clock or the inputs have been noted so far.
    pub fn seen(&self) -> u64 {
        self.seen.get()
    }

    /// Whether any read so far was of the sound (`audio.*`).
    pub fn song(&self) -> bool {
        self.song.get()
    }

    /// Ask `probe` against `signals` at movie time `g`, keep it, and give
    /// the answer to the word.
    pub fn ask(&self, probe: Probe, signals: &Signals, g: f64) -> Answer {
        self.seen.set(self.seen.get() + 1);
        self.song.set(self.song.get() || probe.of_song());
        let answer = probe.ask(signals, g);
        let since = Since::of(&probe, signals, g);
        // Past the cap the frame is never called unchanged: nothing more
        // is kept, or hashed.
        if self.overflow.get() {
            return answer;
        }
        let mut entries = self.entries.borrow_mut();
        let offset = self.offset.get();
        // A read already kept (a scene reading one signal in two places,
        // or a loop going round several) is kept once; only when it
        // answered the same, so that no read hides another that saw
        // something different. Asked again later the two would answer
        // alike, as they did now.
        let key = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            probe.hash_into(&mut h);
            offset.to_bits().hash(&mut h);
            answer.hash_into(&mut h);
            h.finish()
        };
        let mut index = self.index.borrow_mut();
        let repeat = index.get(&key).is_some_and(|bucket| {
            bucket.iter().any(|&k| {
                let e = &entries[k];
                e.probe == probe && e.offset.to_bits() == offset.to_bits() && e.answer.same(&answer)
            })
        });
        if !repeat {
            let values = self.values.get() + answer.values();
            if entries.len() >= MAX_PROBES || values > MAX_VALUES {
                self.overflow.set(true);
            } else {
                self.values.set(values);
                index.entry(key).or_default().push(entries.len());
                entries.push(Entry {
                    probe,
                    offset,
                    answer: answer.clone(),
                    since,
                });
            }
        }
        answer
    }

    /// What was read, for the movie to keep once the frame is drawn.
    pub fn take(&self) -> Log {
        self.end_sample();
        Log {
            time: self.time.get(),
            steady: self.steady.get(),
            entries: {
                self.index.borrow_mut().clear();
                self.values.set(0);
                std::mem::take(&mut *self.entries.borrow_mut())
            },
            complete: !self.overflow.get(),
        }
    }
}

/// What one drawn frame read.
#[derive(Clone, Debug, Default)]
pub(crate) struct Log {
    time: bool,
    /// The frame's `steadyfor` promise, if it made one.
    steady: Option<f64>,
    entries: Vec<Entry>,
    complete: bool,
}

/// The last frame a movie drew, as far as sleeping goes.
#[derive(Clone, Debug)]
pub(crate) struct Drawn {
    pub time: f64,
    pub ticks: Option<u64>,
    pub log: Log,
    /// The tick it shows promised that later ticks change nothing shown
    /// (`stepsettled`), and the engine believes it: what that tick read.
    pub settled: Option<Log>,
}

/// The ticks a stateful or persistent movie's frame at `time` shows (the
/// engine's own rule, in `Movie::draw`); `None` for a pure movie.
pub(crate) fn ticks_at(meta: &Meta, time: f64) -> Option<u64> {
    let last = last_step_at(time, meta.tick_rate).max(0) as u64;
    match meta.mode {
        Mode::Pure => None,
        Mode::Stateful => Some(last),
        Mode::Persistent => Some(last + 1),
    }
}

/// The time of tick `tick` (the engine's own rule, in `Movie::tick`).
pub(crate) fn tick_time(meta: &Meta, tick: u64) -> f64 {
    tick as f64 * (1.0 / meta.tick_rate)
}

impl Log {
    /// Whether a frame with these reads can be unchanged at another time:
    /// it kept every read, and read no clock or promised `steadyfor`.
    pub fn may_hold(&self) -> bool {
        self.complete && (!self.time || self.steady.is_some())
    }

    /// How many input reads it kept.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether every input read, asked again at `time` (each blur sample
    /// at its own offset), answers as it did. Within a promise (`steady`)
    /// the seconds since an event do not matter; a new event does, and for
    /// the tempo words one still to come that changes the beat they are in.
    pub fn answers_same(&self, signals: &Signals, time: f64, steady: bool) -> bool {
        self.entries.iter().all(|e| {
            let g = time + e.offset;
            if steady && e.since.is_some() {
                Since::of(&e.probe, signals, g) == e.since
            } else {
                e.probe.ask(signals, g).same(&e.answer)
            }
        })
    }
}

impl Drawn {
    /// Whether a frame at `time`, with `signals` as they are now, would read
    /// exactly what this one read, and so draw the same picture. At a later
    /// tick of a settled step, `ticks_same(log, then, now)` says whether
    /// every tick from `then` to `now - 1` would read what the settled tick
    /// (`then - 1`) read: an input that moved and came back between two
    /// frames was read by a tick in between.
    pub fn unchanged_at(
        &self,
        meta: &Meta,
        signals: &Signals,
        time: f64,
        ticks_same: impl FnOnce(&Log, u64, u64) -> bool,
    ) -> bool {
        if !self.log.complete {
            return false;
        }
        let ticks = ticks_at(meta, time);
        if ticks != self.ticks {
            // Later ticks of a settled step change nothing shown while what
            // its tick read answers the same at every later tick's time.
            let (Some(now), Some(then), Some(settled)) = (ticks, self.ticks, &self.settled) else {
                return false;
            };
            if now < then
                || time < self.time
                || !settled.complete
                || !ticks_same(settled, then, now)
            {
                return false;
            }
        }
        // A promise covers later times only, up to its end: a loop's new
        // round (an earlier time) draws again.
        let steady = self
            .log
            .steady
            .is_some_and(|d| time >= self.time && time < self.time + d);
        if self.log.time && time.to_bits() != self.time.to_bits() && !steady {
            return false;
        }
        self.log.answers_same(signals, time, steady)
    }

    pub fn summary(&self) -> FrameReads {
        let mut signals = Vec::new();
        let mut events = Vec::new();
        let mut texts = Vec::new();
        for e in &self.log.entries {
            if let Probe::Text(name) = &e.probe
                && !texts.contains(name)
            {
                texts.push(name.clone());
            }
            for (name, event) in e.probe.names() {
                let list = if event { &mut events } else { &mut signals };
                if !list.iter().any(|n: &String| n == name) {
                    list.push(name.to_string());
                }
            }
        }
        signals.sort();
        events.sort();
        texts.sort();
        FrameReads {
            time: self.log.time,
            signals,
            events,
            texts,
            complete: self.log.complete,
        }
    }
}

/// What the last frame a movie drew read of its inputs
/// ([`Movie::last_frame_reads`](crate::Movie::last_frame_reads)).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FrameReads {
    /// It read the clock: `now`, `progress`, `globaltime`, `frame`, a time
    /// scope that decides by the time what runs, a component's clock and
    /// the like.
    pub time: bool,
    /// The signals it read (`signal`, `signalfloor`, `signalclamp`, `signalago`, `signalat`, `signalseries`,
    /// `signalbetween`, `hassignal`), by name, sorted; a bank read with
    /// `signalbank` is listed by its prefix (`audio.band`).
    pub signals: Vec<String>,
    /// The event tracks it read (`sinceevent`, `eventcount`, `eventtime`, the
    /// tempo words on a track), sorted.
    pub events: Vec<String>,
    /// The text signals it read (`textsignal`), sorted.
    pub texts: Vec<String>,
    /// False when it read more than the engine keeps track of, in which
    /// case the frame is never called unchanged.
    pub complete: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #420: `signalclamp` is exact inside its window of each step and the
    /// window's edge outside it, bit for bit the same all through the hold;
    /// with `lo = hi = 0` it is `signalfloor`.
    #[test]
    fn a_clamped_read_is_exact_in_its_window_and_still_outside() {
        let at = |v: f64, p: &Probe| {
            let mut s = Signals::default();
            s.set("clock", v);
            p.ask(&s, 0.0)
        };
        let tick = Probe::Clamp("clock".into(), 1.0, 0.0, 0.12);
        assert!(at(3600.05, &tick).same(&Answer::Real(3600.05)));
        let held = at(3600.2, &tick);
        assert!(held.same(&Answer::Real(3600.0 + 0.12)));
        assert!(at(3600.5, &tick).same(&held));
        assert!(at(3600.999, &tick).same(&held));
        assert!(!at(3601.01, &tick).same(&held));
        // A window at the end of the step: still before it, exact in it.
        let melt = Probe::Clamp("clock".into(), 1.0, 0.4, 1.0);
        assert!(at(3600.1, &melt).same(&at(3600.39, &melt)));
        assert!(at(3600.7, &melt).same(&Answer::Real(3600.7)));
        // lo = hi = 0 is the floor.
        let none = Probe::Clamp("clock".into(), 60.0, 0.0, 0.0);
        let floor = Probe::Floor("clock".into(), 60.0);
        for v in [3600.0, 3601.5, 3659.99, 3660.0, -0.5] {
            assert!(at(v, &none).same(&at(v, &floor)), "{v}");
        }
        // Not finite: given as it is, no panic.
        assert!(at(f64::INFINITY, &tick).same(&Answer::Real(f64::INFINITY)));
        let nan = at(f64::NAN, &tick);
        assert!(nan.same(&Answer::Real(f64::NAN)));
    }

    /// #181: answers are compared bit for bit, every reading of a series.
    #[test]
    fn answers_compare_exactly() {
        let nan = f64::NAN;
        assert!(Answer::Real(nan).same(&Answer::Real(nan)));
        assert!(!Answer::Real(0.0).same(&Answer::Real(-0.0)));
        let a = Answer::Reals(vec![1.0, 2.0, 3.0]);
        assert!(a.same(&Answer::Reals(vec![1.0, 2.0, 3.0])));
        assert!(!a.same(&Answer::Reals(vec![1.0, 2.0, 3.0 + f64::EPSILON * 4.0])));
        assert!(!a.same(&Answer::Reals(vec![1.0, 2.0])));
        assert!(!Answer::Int(1).same(&Answer::Real(1.0)));
    }

    /// #775: a movie's signals are a view of a shared copy, so a read that
    /// went to its own empty maps would answer as if there were none. Every
    /// probe there is answers through the view as it does without.
    #[test]
    fn every_read_answers_the_same_through_a_shared_copy() {
        let rule = BeatRule {
            level: 0.3,
            gap: 0.28,
            quiet: 0.1,
        };
        let phase = PhaseRule {
            base: 0.1,
            k: 1.0,
            gate: 0.1,
            hold: 1.5,
        };
        let peak = PeakRule {
            fall: 0.1,
            gate: 0.1,
            hold: 1.5,
        };
        let level = || audio::LEVEL.to_string();
        let mut probes = vec![
            Probe::Signal(level()),
            Probe::Ago(level(), 0.3),
            Probe::Floor(level(), 0.01),
            Probe::Clamp(level(), 0.1, 0.02, 0.08),
            Probe::At(level(), 4.0),
            Probe::Series(level(), 2.0, 9),
            Probe::Between(level(), 1.0, 5.0, 9),
            Probe::Since(audio::ONSET.into()),
            Probe::Count(audio::ONSET.into()),
            Probe::EventTime(audio::ONSET.into(), 3),
            Probe::Has(level()),
            Probe::Bank(audio::BAND.into(), 4),
            Probe::Text("title".into()),
            Probe::OnsetPulse(0.4),
            Probe::Quiet(0.1, 0.5),
            Probe::Phase(level(), phase, None),
            Probe::QuietSince(0.1),
            Probe::QuietStop(0.1, 0.5),
            Probe::Rise(0.1, 0.5, 1.0),
            Probe::Gains(4, peak, 4.0, 1.0, None),
        ];
        for read in [BeatOf::Length, BeatOf::Count, BeatOf::Kick] {
            probes.push(Probe::Tempo(audio::ONSET.into(), 0.7, read));
        }
        for read in [
            BeatRead::Count,
            BeatRead::Since,
            BeatRead::Pulse(0.4),
            BeatRead::Tempo,
            BeatRead::Through,
            BeatRead::Time(1),
        ] {
            probes.push(Probe::Beat(rule, read));
        }
        // One new here belongs in the list above, if it reads the signals.
        let reads_none = |p: &Probe| match p {
            Probe::Window(..) | Probe::Place(..) => true,
            Probe::Signal(..)
            | Probe::Ago(..)
            | Probe::Floor(..)
            | Probe::Clamp(..)
            | Probe::At(..)
            | Probe::Series(..)
            | Probe::Between(..)
            | Probe::Since(..)
            | Probe::Count(..)
            | Probe::EventTime(..)
            | Probe::Tempo(..)
            | Probe::Has(..)
            | Probe::Bank(..)
            | Probe::Text(..)
            | Probe::Beat(..)
            | Probe::OnsetPulse(..)
            | Probe::Quiet(..)
            | Probe::Phase(..)
            | Probe::QuietSince(..)
            | Probe::QuietStop(..)
            | Probe::Rise(..)
            | Probe::Gains(..) => false,
        };
        assert!(!probes.iter().any(reads_none));

        // A kick every half second, for the live beat rule to find; then
        // with the producer's own beats; then with the oldest let go.
        let mut live = Signals::default();
        live.set_text("title", Some("Song"));
        for k in 0..1200 {
            let t = f64::from(k) * 0.01;
            let v = 0.2 + 0.7 * (-8.0 * (t % 0.5)).exp();
            // Quiet from 9 s on.
            let v = if t > 9.0 { 0.0 } else { v };
            live.record(audio::LEVEL, t, v);
            live.record_bank(audio::BAND, t, &[v, v * 0.6, v * 0.3, 0.1]);
            if k % 50 == 0 && t < 9.0 {
                live.push_event(audio::ONSET, t);
            }
        }
        let mut told = live.clone();
        for k in 0..18 {
            told.push_event(audio::BEAT, f64::from(k) * 0.5);
        }
        let mut long = told.clone();
        for name in [audio::ONSET, audio::BEAT] {
            let gone = crate::signals::Dropped {
                count: 40,
                last: -0.5,
            };
            long.dropped.insert(name.into(), gone);
        }
        let none = Signals::default();
        let mut heard = vec![false; probes.len()];
        for own in [&live, &told, &long] {
            let view = own.view();
            assert!(view.base().is_some());
            for t in 0..48 {
                let g = f64::from(t) * 0.25 + 0.05;
                for (p, heard) in probes.iter().zip(&mut heard) {
                    let answer = p.ask(own, g);
                    assert!(p.ask(&view, g).same(&answer), "{p:?} at {g}");
                    assert_eq!(Since::of(p, &view, g), Since::of(p, own, g), "{p:?}");
                    *heard |= !answer.same(&p.ask(&none, g));
                }
            }
        }
        for (p, heard) in probes.iter().zip(heard) {
            assert!(heard, "{p:?} never told these signals from none");
        }
    }
}
