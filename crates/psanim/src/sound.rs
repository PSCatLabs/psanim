//! Sound out: the `sound` word and the outbox a host drains (#473).
//!
//! PostScript says when and what kind; the host makes the sound
//! (`docs/audio.md`, "Sound out"). `/name sound` or `/name opts sound`
//! is said only where code runs exactly once for each moment, in order:
//! a simulation's `step` and a persistent movie's scene, both run by
//! [`crate::Movie`]'s tick. The engine stamps each sound with its tick's
//! time and keeps it until the host takes it ([`crate::Movie::take_sounds`]).
//! Anywhere else (a pure scene, setup, an overlay) the word is an error:
//! those run any number of times a moment.

use pscat::host::Value;
use pscat::{Interp, PsError};
use serde_json::json;

use crate::ops::{Shared, fail, reg};
use crate::voice::{MAX_SECONDS, MAX_SEED, MIN_LENGTH};

/// The most sounds one tick may make: more is a runaway loop, not a
/// sound anyone could hear.
pub const MAX_SOUNDS_PER_TICK: usize = 64;

/// The most sounds a movie keeps between calls of
/// [`crate::Movie::take_sounds`]. Past it the oldest are dropped: a host
/// that drains after each frame never comes near it, and a sound older
/// than the newest 4096 is too old for a live host to play.
pub const MAX_SOUNDS: usize = 4096;

/// The longest sound name, in bytes.
pub const MAX_NAME: usize = 64;

/// What a sound may be told, beside its name. Every field is optional:
/// one left out is the voice's own default.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SoundOpts {
    /// `/Gain`, 0 to 1.
    pub gain: Option<f64>,
    /// `/Pitch`, in hertz.
    pub pitch: Option<f64>,
    /// `/Length`, in seconds.
    pub length: Option<f64>,
    /// `/Pan`, -1 (left) to 1 (right).
    pub pan: Option<f64>,
    /// `/From`, in hertz: where a glide starts.
    pub from: Option<f64>,
    /// `/Hold`, in seconds: how long a glide holds `/Pitch` after it.
    pub hold: Option<f64>,
    /// `/Seed`, a whole number 0 to 2147483647: which noise a noise voice
    /// makes (#569).
    pub seed: Option<f64>,
}

impl SoundOpts {
    /// The options as a JSON object with the PostScript keys, leaving out
    /// the ones not given.
    pub fn to_json(&self) -> serde_json::Value {
        let mut m = serde_json::Map::new();
        for (k, v) in [
            ("Gain", self.gain),
            ("Pitch", self.pitch),
            ("Length", self.length),
            ("Pan", self.pan),
            ("From", self.from),
            ("Hold", self.hold),
            ("Seed", self.seed),
        ] {
            if let Some(v) = v {
                m.insert(k.into(), json!(v));
            }
        }
        serde_json::Value::Object(m)
    }
}

/// One sound a tick made.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    /// The movie time of the tick that made it, in seconds.
    pub t: f64,
    /// The sound's name, without the slash (`thud`).
    pub name: String,
    pub opts: SoundOpts,
    /// The tick ran only to catch up: run again after a seek back or a
    /// failed tick (its sound was given out the first time), or run by the
    /// first frame drawn, or one earlier than the last, to reach the step
    /// the frame one interval before it would show (`render --from`, a
    /// host that starts late, a seek); that frame's own ticks are fresh,
    /// as in play, so a loop that wraps sounds again. A consumer that plays
    /// or mixes sounds drops these. Sounds not yet taken of ticks a
    /// rollback runs again are taken back, and said again as they run.
    pub catchup: bool,
}

impl Sound {
    /// `{"t":0.5,"name":"thud","opts":{"Gain":0.5},"catchup":false}`
    pub fn to_json(&self) -> serde_json::Value {
        json!({
            "t": self.t,
            "name": self.name,
            "opts": self.opts.to_json(),
            "catchup": self.catchup,
        })
    }
}

/// The most cues a movie may declare (`/Cues`): more is a runaway loop
/// in the code that builds the list.
pub const MAX_CUES: usize = 10_000;

/// A sound at a time known before the film starts: an entry of the
/// declaration's `/Cues` (#194). A host plays it at `t`, movie time, as
/// the frame showing `t` goes up: no tick, so no frame's lag.
#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    /// Seconds of movie time.
    pub t: f64,
    /// The sound's name, without the slash (`thud`).
    pub name: String,
    pub opts: SoundOpts,
}

impl Cue {
    /// `{"t":1.3,"name":"thud","opts":{"Gain":0.5}}`
    pub fn to_json(&self) -> serde_json::Value {
        json!({"t": self.t, "name": self.name, "opts": self.opts.to_json()})
    }
}

/// Read the declaration's `/Cues`: an array of `[t /name]`, `[t /name
/// gain]` or `[t /name << options >>]`, the options `sound` takes (so
/// `barcues`'s list goes in as it is). An error is what comes after the words
/// "/Cues in the animation dictionary".
pub(crate) fn cues_of(v: &Value) -> Result<Vec<Cue>, String> {
    const CUE: &str = "[t /name], [t /name gain] or [t /name << /Gain 0.5 /Pitch 660 >>]";
    let Value::Array(items) = v else {
        return Err(format!(
            " must be an array of cues, each {CUE}, like [ [1.3 /thud] [2.3 /thud 0.6] ]"
        ));
    };
    if items.len() > MAX_CUES {
        return Err(format!(
            " may have at most {MAX_CUES} cues, not {}",
            items.len()
        ));
    }
    let mut cues = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let Value::Array(parts) = item else {
            return Err(format!(": cue {i} is not an array. A cue is {CUE}"));
        };
        if !(2..=3).contains(&parts.len()) {
            return Err(format!(
                ": cue {i} has {} elements, not 2 or 3. A cue is {CUE}",
                parts.len()
            ));
        }
        let Some(t) = parts[0].as_f64().filter(|t| t.is_finite() && *t >= 0.0) else {
            return Err(format!(
                ": cue {i}'s time must be a number of seconds, 0 or more. A cue is {CUE}"
            ));
        };
        let Some(name) = name_of(parts[1].clone()).filter(|n| !n.is_empty() && n.len() <= MAX_NAME)
        else {
            return Err(format!(
                ": cue {i}'s sound must be a name of 1 to {MAX_NAME} bytes, like /thud. A cue is {CUE}"
            ));
        };
        let opts = match parts.get(2) {
            None => SoundOpts::default(),
            Some(d @ Value::Dict(_)) => opts_of(d).map_err(|e| format!(": cue {i}: {e}"))?,
            Some(g) => match g.as_f64().filter(|g| (0.0..=1.0).contains(g)) {
                Some(g) => SoundOpts {
                    gain: Some(g),
                    ..SoundOpts::default()
                },
                None => {
                    return Err(format!(
                        ": cue {i}'s third element must be a gain from 0 to 1 or a dictionary of the options `sound` takes"
                    ));
                }
            },
        };
        cues.push(Cue { t, name, opts });
    }
    Ok(cues)
}

/// What a movie's ticks made since the last collection.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sounds {
    /// Oldest first.
    pub list: Vec<Sound>,
    /// Sounds dropped, the oldest first, to keep at most [`MAX_SOUNDS`].
    pub dropped: usize,
}

impl Sounds {
    /// The list as a JSON array of [`Sound::to_json`]: what the C library's
    /// `psanim_sounds` and the browser build's `pa_sounds_ptr` give.
    pub fn list_json(&self) -> String {
        serde_json::Value::Array(self.list.iter().map(Sound::to_json).collect()).to_string()
    }
}

/// A movie's sounds not yet taken: at most [`MAX_SOUNDS`], the oldest
/// dropped first (a ring, so a host that never takes them, as the movie
/// `render --contact-sheet` draws its sheet with, pays nothing per sound
/// once it is full).
#[derive(Debug, Default)]
pub(crate) struct Outbox {
    /// Each sound with the tick that made it.
    list: std::collections::VecDeque<(u64, Sound)>,
    dropped: usize,
}

impl Outbox {
    pub(crate) fn push(&mut self, tick: u64, s: Sound) {
        if self.list.len() >= MAX_SOUNDS {
            self.list.pop_front();
            self.dropped += 1;
        }
        self.list.push_back((tick, s));
    }

    pub(crate) fn take(&mut self) -> Sounds {
        Sounds {
            list: std::mem::take(&mut self.list)
                .into_iter()
                .map(|(_, s)| s)
                .collect(),
            dropped: std::mem::take(&mut self.dropped),
        }
    }

    /// Take back the sounds not yet taken of ticks `from` on, which a
    /// rollback is about to run again (on the inputs as they are now):
    /// the earliest such tick whose sound was fresh, if any. A catch-up
    /// sound taken back stays catch-up when its tick runs again.
    pub(crate) fn retract_from(&mut self, from: u64) -> Option<u64> {
        let earliest = self
            .list
            .iter()
            .filter(|(k, s)| *k >= from && !s.catchup)
            .map(|(k, _)| *k)
            .min();
        self.list.retain(|(k, _)| *k < from);
        earliest
    }
}

/// A sound said in a tick, before the engine stamps it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Said {
    pub name: String,
    pub opts: SoundOpts,
}

/// The keys and ranges of the built-in voices (`crate::voice`), so what a
/// step says is what a voice can make. A pitch too high for a host's
/// sample rate (0.45 of it) is the host's to refuse.
const KEYS: &[&str] = &["Gain", "Pitch", "Length", "Pan", "From", "Hold", "Seed"];

/// Read a `sound` options dictionary.
fn opts_of(v: &Value) -> Result<SoundOpts, String> {
    let Value::Dict(entries) = v else {
        return Err("sound takes a name, or a name and a dictionary: /thud sound, /tone << /Pitch 660 /Gain 0.5 >> sound".into());
    };
    let mut o = SoundOpts::default();
    for (k, v) in entries {
        let Some(x) = v.as_f64().filter(|x| x.is_finite()) else {
            return Err(format!("sound's /{k} must be a finite number"));
        };
        let (slot, ok, range) = match k.as_str() {
            "Gain" => (&mut o.gain, (0.0..=1.0).contains(&x), "0 to 1"),
            "Pitch" => (
                &mut o.pitch,
                (20.0..=20_000.0).contains(&x),
                "in hertz, 20 to 20000",
            ),
            "From" => (
                &mut o.from,
                (20.0..=20_000.0).contains(&x),
                "in hertz, 20 to 20000",
            ),
            "Length" => (
                &mut o.length,
                (MIN_LENGTH..=MAX_SECONDS).contains(&x),
                "in seconds, 0.02 to 10",
            ),
            "Hold" => (
                &mut o.hold,
                (0.0..=MAX_SECONDS).contains(&x),
                "in seconds, 0 to 10",
            ),
            "Pan" => (
                &mut o.pan,
                (-1.0..=1.0).contains(&x),
                "-1 (left) to 1 (right)",
            ),
            "Seed" => (
                &mut o.seed,
                (0.0..=MAX_SEED).contains(&x) && x.fract() == 0.0,
                "a whole number, 0 to 2147483647",
            ),
            _ => {
                return Err(format!(
                    "sound has no /{k}. It takes {}",
                    KEYS.iter()
                        .map(|k| format!("/{k}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                ));
            }
        };
        if !ok {
            return Err(format!("sound's /{k} is {range}, not {x}"));
        }
        *slot = Some(x);
    }
    if let (Some(l), Some(h)) = (o.length, o.hold)
        && l + h > MAX_SECONDS
    {
        return Err(format!(
            "sound's /Length plus /Hold is {} s, over {MAX_SECONDS}",
            l + h
        ));
    }
    Ok(o)
}

fn name_of(v: Value) -> Option<String> {
    match v {
        Value::Name(n) => Some(n),
        Value::String(b) => String::from_utf8(b).ok(),
        _ => None,
    }
}

pub(crate) fn install(interp: &mut Interp, ctx: &Shared) {
    // /name sound -   or   /name opts sound -
    reg(interp, ctx, "sound", |i, ctx| {
        if ctx.borrow().sounding.is_none() {
            ctx.borrow_mut().failure = Some((
                "soundplace",
                "`sound` outside a simulation's `step` or a persistent movie's scene".into(),
            ));
            return fail(
                ctx,
                PsError::UndefinedResult,
                "`sound` works only in a simulation's `step` or a persistent movie's scene (not its overlay), which run once for each moment, in order. A pure scene, an overlay and setup run any number of times a moment (`check`, `sheet`, motion blur, a parallel render, a host that sleeps), so a sound there has no single time. For a sound at a time known in advance (a storyboard beat, a mark), declare it in the animation dictionary's `/Cues`: `/Cues [ [1.3 /thud] ]`; to sound on what happens while it runs, make the movie a simulation (`/step`) and say `sound` there",
            );
        }
        let top = i.pop_value()?;
        let (name, opts) = if matches!(top, Value::Dict(_)) {
            let opts = match opts_of(&top) {
                Ok(o) => o,
                Err(msg) => return fail(ctx, PsError::Rangecheck, msg),
            };
            (i.pop_value()?, opts)
        } else {
            (top, SoundOpts::default())
        };
        let Some(name) = name_of(name).filter(|n| !n.is_empty() && n.len() <= MAX_NAME) else {
            return fail(
                ctx,
                PsError::Typecheck,
                format!(
                    "sound takes a name of 1 to {MAX_NAME} bytes: /thud sound, /tone << /Pitch 660 >> sound"
                ),
            );
        };
        let mut c = ctx.borrow_mut();
        let Some(said) = c.sounding.as_mut() else {
            return Ok(());
        };
        if said.len() >= MAX_SOUNDS_PER_TICK {
            drop(c);
            return fail(
                ctx,
                PsError::Limitcheck,
                format!(
                    "more than {MAX_SOUNDS_PER_TICK} sounds in one tick: a loop in `step` sounds every time round, or sounds every ball instead of each hit"
                ),
            );
        }
        said.push(Said { name, opts });
        Ok(())
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dict(entries: &[(&str, Value)]) -> Value {
        Value::Dict(
            entries
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
        )
    }

    #[test]
    fn options_are_read_and_checked() {
        let o = opts_of(&dict(&[
            ("Gain", Value::Real(0.5)),
            ("Pitch", Value::Int(660)),
            ("Length", Value::Real(0.25)),
            ("Pan", Value::Real(-1.0)),
            ("From", Value::Int(220)),
            ("Hold", Value::Real(0.5)),
            ("Seed", Value::Int(7)),
        ]))
        .unwrap();
        assert_eq!(
            o,
            SoundOpts {
                gain: Some(0.5),
                pitch: Some(660.0),
                length: Some(0.25),
                pan: Some(-1.0),
                from: Some(220.0),
                hold: Some(0.5),
                seed: Some(7.0),
            }
        );
        assert_eq!(
            o.to_json().to_string(),
            r#"{"From":220.0,"Gain":0.5,"Hold":0.5,"Length":0.25,"Pan":-1.0,"Pitch":660.0,"Seed":7.0}"#
        );
        // The voices' own options (crate::voice::KEYS) are all taken.
        for k in crate::voice::KEYS {
            assert!(KEYS.contains(k), "/{k}");
        }
        assert_eq!(opts_of(&dict(&[])).unwrap(), SoundOpts::default());
        for (k, v) in [
            ("Gain", 1.5),
            ("Gain", -0.1),
            ("Pitch", 0.0),
            ("Pitch", 19.0),
            ("Pitch", 20_001.0),
            ("From", 10.0),
            ("Length", 0.0),
            ("Length", 0.01),
            ("Length", 11.0),
            ("Hold", -0.1),
            ("Hold", 10.5),
            ("Pan", 1.5),
            ("Seed", -1.0),
            ("Seed", 0.5),
            ("Seed", 2_147_483_648.0),
            ("Gain", f64::NAN),
        ] {
            assert!(opts_of(&dict(&[(k, Value::Real(v))])).is_err(), "/{k} {v}");
        }
        let e = opts_of(&dict(&[("Volume", Value::Real(1.0))])).unwrap_err();
        assert!(
            e.contains("/Gain /Pitch /Length /Pan /From /Hold /Seed"),
            "{e}"
        );
        let top = opts_of(&dict(&[("Seed", Value::Real(MAX_SEED))])).unwrap();
        assert_eq!(top.seed, Some(MAX_SEED));
        let e = opts_of(&dict(&[
            ("Length", Value::Real(6.0)),
            ("Hold", Value::Real(6.0)),
        ]))
        .unwrap_err();
        assert!(e.contains("over 10"), "{e}");
        assert!(opts_of(&dict(&[("Gain", Value::Name("x".into()))])).is_err());
    }

    #[test]
    fn cues_are_read_and_checked() {
        let cue = |parts: Vec<Value>| Value::Array(parts);
        let cues = cues_of(&Value::Array(vec![
            cue(vec![Value::Real(1.3), Value::Name("thud".into())]),
            cue(vec![
                Value::Int(2),
                Value::String(b"piano-c4".to_vec()),
                Value::Real(0.6),
            ]),
            // barcues's shape: the options `sound` takes.
            cue(vec![
                Value::Real(3.0),
                Value::Name("glide".into()),
                dict(&[
                    ("Pitch", Value::Real(557.0)),
                    ("From", Value::Int(220)),
                    ("Hold", Value::Real(0.45)),
                    ("Gain", Value::Real(0.42)),
                ]),
            ]),
        ]))
        .unwrap();
        assert_eq!(cues.len(), 3);
        assert_eq!((cues[0].t, cues[0].name.as_str()), (1.3, "thud"));
        assert_eq!(cues[0].opts, SoundOpts::default());
        assert_eq!(cues[1].name, "piano-c4");
        assert_eq!(cues[1].opts.gain, Some(0.6));
        assert_eq!(cues[2].opts.pitch, Some(557.0));
        assert_eq!(cues[2].opts.hold, Some(0.45));
        assert_eq!(
            cues[1].to_json().to_string(),
            r#"{"name":"piano-c4","opts":{"Gain":0.6},"t":2.0}"#
        );
        assert!(cues_of(&Value::Array(vec![])).unwrap().is_empty());
        let thud = || Value::Name("thud".into());
        for (bad, says) in [
            (Value::Real(1.0), "an array of cues"),
            (
                Value::Array(vec![Value::Real(1.0)]),
                "cue 0 is not an array",
            ),
            (
                Value::Array(vec![cue(vec![Value::Real(1.0)])]),
                "1 elements",
            ),
            (
                Value::Array(vec![cue(vec![Value::Real(-1.0), thud()])]),
                "time",
            ),
            (
                Value::Array(vec![cue(vec![Value::Real(f64::NAN), thud()])]),
                "time",
            ),
            (
                Value::Array(vec![cue(vec![Value::Real(1.0), Value::Int(3)])]),
                "a name of 1 to 64",
            ),
            (
                Value::Array(vec![cue(vec![
                    Value::Real(1.0),
                    Value::Name("x".repeat(65)),
                ])]),
                "a name of 1 to 64",
            ),
            (
                Value::Array(vec![cue(vec![Value::Real(1.0), thud(), Value::Real(1.5)])]),
                "a gain from 0 to 1",
            ),
            (
                Value::Array(vec![cue(vec![
                    Value::Real(1.0),
                    thud(),
                    dict(&[("Pitch", Value::Real(5.0))]),
                ])]),
                "cue 0: sound's /Pitch",
            ),
            (
                Value::Array(vec![cue(vec![
                    Value::Real(1.0),
                    thud(),
                    Value::Real(0.5),
                    Value::Real(0.5),
                ])]),
                "4 elements",
            ),
        ] {
            let e = cues_of(&bad).unwrap_err();
            assert!(e.contains(says), "{bad:?}: {e}");
        }
        let many = Value::Array(vec![cue(vec![Value::Real(0.0), thud()]); MAX_CUES + 1]);
        assert!(cues_of(&many).unwrap_err().contains("at most"));
    }

    #[test]
    fn the_outbox_keeps_the_newest() {
        let mut s = Outbox::default();
        for k in 0..MAX_SOUNDS + 3 {
            s.push(
                k as u64,
                Sound {
                    t: k as f64,
                    name: "tick".into(),
                    opts: SoundOpts::default(),
                    catchup: false,
                },
            );
        }
        let s = s.take();
        assert_eq!(s.list.len(), MAX_SOUNDS);
        assert_eq!(s.dropped, 3);
        assert_eq!(s.list[0].t, 3.0);
    }
}
