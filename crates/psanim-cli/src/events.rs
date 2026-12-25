//! Finding a track of events by the name a person types: what
//! `sheet --events NAME` and `check --sync NAME` take; and what `check` says
//! of a track a movie follows that has none.

use psanim::{Meta, Movie, Signals, SilentTrack, audio};

/// The movie's own sounds as one track: every entry of `/Cues`.
pub const CUES: &str = "cues";

/// The events `name` stands for, in seconds of movie time, ascending: an
/// event track of the signals (`audio.beat`, or a CSV's own; the header's
/// `!` may be left on), `cues` for the declaration's `/Cues`, or the name of
/// one of those sounds (`thud`). A track in the signals wins over a cue.
///
/// Empty when the sound was analysed and has none (a song with no clear
/// beat). A name nothing has is an error that lists what there is.
pub fn find(name: &str, signals: &Signals, meta: &Meta) -> Result<(String, Vec<f64>), String> {
    let name = name.trim_start_matches('/').trim_end_matches('!');
    if let Some(times) = signals.events.get(name) {
        return Ok((name.to_string(), times.clone()));
    }
    let mut cues: Vec<f64> = meta
        .cues
        .iter()
        .filter(|c| name == CUES || c.name == name)
        .map(|c| c.t)
        .collect();
    if !cues.is_empty() {
        cues.sort_by(f64::total_cmp);
        return Ok((name.to_string(), cues));
    }
    if [audio::BEAT, audio::ONSET].contains(&name) && crate::analyze::has_audio(signals) {
        return Ok((name.to_string(), Vec::new()));
    }
    let mut have = listed(signals);
    if !meta.cues.is_empty() {
        have.push(format!("{CUES} ({})", meta.cues.len()));
    }
    Err(if have.is_empty() {
        format!(
            "no events called '{name}', nor any others: give a soundtrack with --audio FILE, a --signals CSV with a column headed `{name}!`, or a movie with /Cues"
        )
    } else {
        format!(
            "no events called '{name}': there {} {}",
            if have.len() == 1 { "is" } else { "are" },
            have.join(", ")
        )
    })
}

/// The event tracks of `signals`, each with how many events it has.
fn listed(signals: &Signals) -> Vec<String> {
    signals
        .events
        .iter()
        .map(|(n, t)| format!("{n} ({})", t.len()))
        .collect()
}

/// A time no movie means: near the million seconds `eventtime` answers for
/// an event that is not there, or past it.
const NEVER: f64 = 9e5;

/// What `check` says of the event tracks `movie` follows that have no
/// events (#447), once its frames are drawn: a warning for each it does not
/// provide for, a note for one it does (a tempo of its own, another time in
/// place of an `eventtime` of a million).
pub fn silent(
    movie: &Movie,
    signals: &Signals,
    warnings: &mut Vec<String>,
    notes: &mut Vec<String>,
) {
    let meta = movie.meta();
    let late = meta.duration >= NEVER
        || meta.beats.iter().any(|b| b.end >= NEVER)
        || meta.cuts.iter().any(|t| *t >= NEVER)
        || meta.cues.iter().any(|c| c.t >= NEVER);
    for track in movie.silent_tracks() {
        let SilentTrack {
            name,
            beats,
            counts,
            own_tempo,
            asked,
            waited,
            hosted,
        } = &track;
        let timed = *asked && late;
        // The host sends the events, but none before setup is over: only a
        // timeline built on one is wrong there too.
        if *hosted && !timed {
            continue;
        }
        let pass = what_to_pass(name, signals);
        if !timed && !waited && (*own_tempo || *asked) {
            let still = if *beats {
                ", but `countnow` and `kick` are 0 throughout"
            } else {
                ""
            };
            notes.push(format!(
                "the event track `/{name}` has no events here: the movie looks ready for that{still}. {pass}"
            ));
            continue;
        }
        let mut then = Vec::new();
        if *beats {
            then.push("`countnow` and `kick` are 0 throughout".to_string());
        }
        if *counts {
            then.push(
                "`counts` goes by 120 beats a minute, the tempo when none is set".to_string(),
            );
        }
        if timed {
            then.push(format!(
                "`eventtime` is a million where there is no such event, and the movie's length, storyboard, /Cuts or /Cues rest on it (it is {} s long)",
                meta.duration
            ));
        } else if *waited {
            then.push(
                "`eventtime` is a million where there is no such event, so what is timed by it never comes".to_string(),
            );
        }
        let fallback = if timed || *waited {
            format!(
                " To have the movie work without the track too, give the time a fallback: `/{name} 16 eventtime dup 1e5 gt {{ pop 16 counts }} if`"
            )
        } else {
            String::new()
        };
        warnings.push(format!(
            "the movie follows the event track `/{name}`, which has no events here: {}. {pass}{fallback}",
            then.join("; ")
        ));
    }
}

/// How to give the track `name` its events.
fn what_to_pass(name: &str, signals: &Signals) -> String {
    let column = format!("a --signals CSV with a column headed `{name}!`");
    if [audio::BEAT, audio::ONSET].contains(&name) {
        return if crate::analyze::has_audio(signals) {
            format!(
                "The signals have none: `psanim analyze` found none in the sound, or a CSV given has no such column. Set the tempo yourself (`96 tempo`), or pass {column}."
            )
        } else {
            "Pass the soundtrack with --audio FILE, to `sheet`, `frame` and `render` as well."
                .to_string()
        };
    }
    let have = listed(signals);
    if have.is_empty() {
        format!(
            "Pass {column}, to `sheet`, `frame` and `render` as well (a widget whose live host sends them needs none)."
        )
    } else {
        format!(
            "The signals given have {}: name one of those, or pass {column}.",
            have.join(", ")
        )
    }
}

/// The first frame drawn at or after an event at `t`, the first that can
/// show it (`t name sinceevent` counts from there): `None` before the movie
/// starts or once it has ended.
pub fn frame_of(t: f64, meta: &Meta) -> Option<u64> {
    let f = (t * meta.fps - 1e-6).ceil();
    (t > -1e-9 && f < meta.frames as f64).then_some(f.max(0.0) as u64)
}
