//! Finding a track of events by the name a person types: what
//! `sheet --events NAME` and `check --sync NAME` take; and what `check` says
//! of a track a movie follows that has none.

use psanim::{Meta, Movie, Signals, audio, is_never};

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

/// The most tracks `check` speaks of, and the most it lists.
const MOST: usize = 8;

/// What `check` says of the event tracks `movie` follows that have no
/// events (#447), once its frames are drawn: a warning for each it does not
/// provide for, a note for one it may (a tempo of its own, or an
/// `eventtime` of a million that was not seen used as a time). `source` is
/// the program, `length_given` whether its length came from `--duration`.
pub fn silent(
    movie: &Movie,
    source: &str,
    signals: &Signals,
    length_given: bool,
    warnings: &mut Vec<String>,
    notes: &mut Vec<String>,
) {
    let mut tracks = movie.silent_tracks();
    if tracks.is_empty() {
        return;
    }
    let meta = movie.meta();
    // A movie that writes such a number (`1e6` for "until the end") may use
    // that one: then a time near it says nothing of the track.
    let own = writes_never(source);
    let late = !own
        && ((!length_given && is_never(meta.duration))
            || meta
                .beats
                .iter()
                .any(|b| is_never(b.start) || is_never(b.end))
            || meta.cuts.iter().any(|t| is_never(*t))
            || meta.cues.iter().any(|c| is_never(c.t)));
    // The host sends the events, but none before setup is over: only a
    // timeline built on one is wrong there too.
    tracks.retain(|t| !t.hosted || (t.asked && late));
    let asked: Vec<String> = tracks
        .iter()
        .filter(|t| t.asked)
        .take(MOST)
        .map(|t| format!("`/{}`", short(&t.name)))
        .collect();
    let of = if asked.len() > 1 {
        format!(" (of {})", asked.join(", "))
    } else {
        String::new()
    };
    for track in tracks.iter().take(MOST) {
        let name = short(&track.name);
        let timed = track.asked && late;
        let waited = track.waited && !own;
        let pass = what_to_pass(&track.name, signals);
        if !timed && !waited && (track.asked || (track.own_tempo && !track.counts)) {
            let still = if track.beats {
                ": `countnow` and `kick` are 0 throughout"
            } else {
                ""
            };
            notes.push(format!(
                "the event track `/{name}`, which the movie asks for, has no events here{still}. That is fine if the movie provides for it. Otherwise, {}",
                pass[..1].to_lowercase() + &pass[1..]
            ));
            continue;
        }
        let mut then = Vec::new();
        if track.beats {
            then.push("`countnow` and `kick` are 0 throughout".to_string());
        }
        if track.counts {
            then.push(
                "`counts` goes by 120 beats a minute, the tempo when none is set".to_string(),
            );
        }
        let mut fallback = String::new();
        if timed || waited {
            then.push(format!(
                "`eventtime` is a million where there is no such event{of}, {}",
                if timed {
                    format!(
                        "and the movie's length, storyboard, /Cuts or /Cues rest on it (it is {} s long)",
                        meta.duration
                    )
                } else {
                    "so what is timed by it never comes".to_string()
                }
            ));
            fallback = format!(
                " To have the movie work without the track too, give the time a fallback: `/{name} 16 eventtime dup 1e5 gt {{ pop 16 counts }} if`"
            );
        }
        warnings.push(format!(
            "the movie follows the event track `/{name}`, which has no events here: {}. {pass}{fallback}",
            then.join("; ")
        ));
    }
    if tracks.len() > MOST {
        notes.push(format!(
            "{} more event tracks the movie asks for have no events here",
            tracks.len() - MOST
        ));
    }
}

/// Whether the program has a number near a million, outside its comments.
fn writes_never(source: &str) -> bool {
    source
        .split(['\n', '\r'])
        .map(|l| l.split('%').next().unwrap_or(l))
        .flat_map(|l| l.split(|c: char| c.is_whitespace() || "[]{}()<>/".contains(c)))
        .any(|w| w.parse().is_ok_and(is_never))
}

/// A track's name as a message shows it: a program can make one of any
/// length, and of control characters.
fn short(name: &str) -> String {
    let mut chars = name.chars();
    let shown = chars.by_ref().take(60);
    let mut out: String = shown
        .map(|c| if c.is_control() { '\u{FFFD}' } else { c })
        .collect();
    if chars.next().is_some() {
        out.push_str("...");
    }
    out
}

/// How to give the track `name` its events.
fn what_to_pass(name: &str, signals: &Signals) -> String {
    let column = format!(
        "a --signals CSV with its events in a column headed `{}!`",
        short(name)
    );
    if [audio::BEAT, audio::ONSET].contains(&name) {
        return if crate::analyze::has_audio(signals) {
            format!(
                "The signals have none: `psanim analyze` found none in the sound, or a CSV given has no such column. Set a tempo in place of the track (`96 tempo`), or pass {column}."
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
        let more = if have.len() > MOST { ", and more" } else { "" };
        format!(
            "The signals given have {}{more}: name one of those, or pass {column}.",
            have[..have.len().min(MOST)].join(", ")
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
