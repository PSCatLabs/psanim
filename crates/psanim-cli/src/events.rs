//! Finding a track of events by the name a person types: what
//! `sheet --events NAME` and `check --sync NAME` take.

use psanim::{Meta, Signals, audio};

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
    let mut have: Vec<String> = signals
        .events
        .iter()
        .map(|(n, t)| format!("{n} ({})", t.len()))
        .collect();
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

/// The first frame drawn at or after an event at `t`, the first that can
/// show it (`t name sinceevent` counts from there): `None` before the movie
/// starts or once it has ended.
pub fn frame_of(t: f64, meta: &Meta) -> Option<u64> {
    let f = (t * meta.fps - 1e-6).ceil();
    (t > -1e-9 && f < meta.frames as f64).then_some(f.max(0.0) as u64)
}
