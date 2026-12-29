//! External inputs: time-varying signals and discrete events.
//!
//! A signal is a number that varies with time and is not computed by the
//! animation: a mouse coordinate, an audio level, a value read from a data
//! file. An event track is a list of moments: beats, key presses, cues.
//! A program reads them with `signal`, `sinceevent` and `eventcount`.
//! A text signal is a short string a host sets (a name to show, a title
//! now playing), read with `textsignal`: data, never run. A file can give
//! one that changes with time, held from each of its times to the next.
//!
//! For an offline render the host loads them from data, so the render is
//! reproducible. For a live host (the browser player) the host overwrites
//! the current value of a signal before each frame. The program cannot tell
//! the difference, which is the point.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

pub use crate::pace::beat_length;

/// How a sampled signal is read between its samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Interpolation {
    /// Straight lines between samples.
    #[default]
    Linear,
    /// Each sample holds until the next.
    Step,
}

/// A sampled signal: `(time, value)` pairs in time order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub samples: Vec<(f64, f64)>,
    pub interpolation: Interpolation,
}

impl Track {
    /// A signal that has one value at all times.
    pub fn constant(value: f64) -> Track {
        Track {
            samples: vec![(0.0, value)],
            interpolation: Interpolation::Step,
        }
    }

    /// The signal's value at time `t`. Before the first sample it is the
    /// first value, after the last the last; an empty track reads 0.
    pub fn at(&self, t: f64) -> f64 {
        let s = &self.samples;
        let Some(first) = s.first() else { return 0.0 };
        if t <= first.0 {
            return first.1;
        }
        // The first sample strictly after t.
        let i = s.partition_point(|(st, _)| *st <= t);
        if i >= s.len() {
            return s[s.len() - 1].1;
        }
        let (a, b) = (s[i - 1], s[i]);
        match self.interpolation {
            Interpolation::Step => a.1,
            Interpolation::Linear => {
                let span = b.0 - a.0;
                if span <= 0.0 {
                    b.1
                } else {
                    a.1 + (b.1 - a.1) * ((t - a.0) / span)
                }
            }
        }
    }
}

/// A text signal over time: `(time, text)` pairs in time order, each text
/// held from its time until the next one's. Before the first there is no
/// text, so `textsignal` gives its default.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextTrack {
    pub samples: Vec<(f64, String)>,
}

impl TextTrack {
    /// A text signal that has one text at all times.
    pub fn constant(text: &str) -> TextTrack {
        TextTrack {
            samples: vec![(f64::NEG_INFINITY, text.to_string())],
        }
    }

    /// The text at time `t`: the latest sample at or before it, if any.
    pub fn at(&self, t: f64) -> Option<&str> {
        let i = self.samples.partition_point(|(st, _)| *st <= t);
        i.checked_sub(1).map(|i| self.samples[i].1.as_str())
    }
}

/// The signals and event tracks a movie can read, by name.
///
/// The movies loaded from one [`Options`](crate::Options), or from clones
/// of it made after the first of them, share one copy of its signals,
/// however many threads they render on. A movie whose host sets or records
/// a signal takes a copy of its own at that first write.
#[derive(Clone, Debug, Default)]
pub struct Signals {
    pub tracks: BTreeMap<String, Track>,
    /// Event times in seconds, ascending.
    pub events: BTreeMap<String, Vec<f64>>,
    /// Events a live host pushed past [`Signals::MAX_EVENTS`] and that were
    /// let go, by track: still counted by [`Signals::last_event`].
    pub dropped: BTreeMap<String, Dropped>,
    /// Where the last count of audio beats stopped (pkaudio's live beat
    /// rule), so the next one goes on from there. The methods that can
    /// change a reading it decided on forget it; code that edits `tracks`
    /// or `events` directly after a frame has been drawn must not rely on it
    /// (a copy, `clone`, starts without one).
    pub(crate) scan_memo: crate::listen::ScanMemo,
    /// The `audiophase` integrals so far, so the next frame goes on from
    /// them; forgotten for a signal whose readings change as `scan_memo`'s.
    pub(crate) phase_memo: crate::listen::PhaseMemo,
    /// The `bandgains` band peaks so far; forgotten for a band whose
    /// readings change, and all of them when the level's do.
    pub(crate) peak_memo: crate::listen::PeakMemo,
    /// The text signals, by name: each text at most [`Signals::MAX_TEXT`]
    /// bytes of UTF-8, read with `textsignal`. A host's
    /// [`Signals::set_text`] gives a constant; a CSV a track.
    pub texts: BTreeMap<String, TextTrack>,
    /// What `eventtime` answers on this one track for an event that is not
    /// there, in place of a million: how `Movie::silent_tracks` finds the
    /// times that rest on it.
    pub(crate) stand_in: Option<(String, f64)>,
    /// Only in the signals a movie holds ([`Signals::view`]): the shared
    /// ones it reads, its own maps being empty, until it writes
    /// ([`Signals::own`]). So code in this crate reads the maps through
    /// [`Signals::data`].
    base: Option<Arc<Signals>>,
    /// The copy the movies loaded from these signals share.
    shared: SharedCopy,
}

/// The copy of some [`Signals`] that movies share, once one was made. A
/// clone of the signals keeps it, and so shares it too.
#[derive(Debug, Default)]
struct SharedCopy(Mutex<Option<Arc<Signals>>>);

impl SharedCopy {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Arc<Signals>>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Clone for SharedCopy {
    fn clone(&self) -> Self {
        SharedCopy(Mutex::new(self.lock().clone()))
    }
}

/// The same signals and events; what is remembered of reading them aside.
impl PartialEq for Signals {
    fn eq(&self, other: &Self) -> bool {
        let (a, b) = (self.data(), other.data());
        a.tracks == b.tracks
            && a.events == b.events
            && a.dropped == b.dropped
            && a.texts == b.texts
            && self.stand_in == other.stand_in
    }
}

/// The oldest events of a live event track, no longer kept one by one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Dropped {
    /// How many.
    pub count: usize,
    /// The latest of their times.
    pub last: f64,
}

/// Cut `v` down to its newest `cap` entries once it has grown a sixteenth
/// past `cap`, so that a host appending one entry at a time pays for the
/// move once every `cap / 16` appends, not on each one. Returns the
/// entries cut, oldest first.
fn prune<T>(v: &mut Vec<T>, cap: usize) -> std::vec::Drain<'_, T> {
    let n = v.len();
    let cut = if n > cap + cap / 16 { n - cap } else { 0 };
    v.drain(..cut)
}

/// The name of member `k` of the bank `prefix`: `audio.band` and 3 give
/// `audio.band.3`.
pub fn bank_name(prefix: &str, k: usize) -> String {
    format!("{prefix}.{k}")
}

/// One cell of a CSV row, and whether it was quoted (`""` is the empty
/// text, an empty bare cell is no value).
struct Cell {
    text: String,
    quoted: bool,
}

impl Cell {
    fn bare(text: &str) -> Cell {
        Cell {
            text: text.to_string(),
            quoted: false,
        }
    }
}

/// Split a CSV row at its commas, a quoted cell (`"a, b"`, `""` for a quote
/// inside) kept whole. Space around a cell is trimmed; inside the quotes it
/// stays.
fn split_quoted(line: &str) -> Result<Vec<Cell>, String> {
    let mut cells = Vec::new();
    let mut rest = line;
    loop {
        let lead = rest.trim_start();
        if let Some(body) = lead.strip_prefix('"') {
            let mut text = String::new();
            let mut chars = body.char_indices();
            let after = loop {
                match chars.next() {
                    None => return Err("a quoted cell has no closing quote".into()),
                    Some((i, '"')) => {
                        if body[i + 1..].starts_with('"') {
                            text.push('"');
                            chars.next();
                        } else {
                            break &body[i + 1..];
                        }
                    }
                    Some((_, c)) => text.push(c),
                }
            };
            cells.push(Cell { text, quoted: true });
            let after = after.trim_start();
            match after.strip_prefix(',') {
                Some(r) => rest = r,
                None if after.is_empty() => return Ok(cells),
                None => return Err(format!("text after a quoted cell: '{after}'")),
            }
        } else {
            match rest.split_once(',') {
                Some((c, r)) => {
                    cells.push(Cell::bare(c.trim()));
                    rest = r;
                }
                None => {
                    cells.push(Cell::bare(rest.trim()));
                    return Ok(cells);
                }
            }
        }
    }
}

/// Whether two maps have the same keys and, by `same`, the same values.
fn maps_same<T>(
    a: &BTreeMap<String, T>,
    b: &BTreeMap<String, T>,
    same: impl Fn(&T, &T) -> bool,
) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|((ka, va), (kb, vb))| ka == kb && same(va, vb))
}

impl Signals {
    /// The signals whose maps hold what these read: the shared ones, or
    /// these themselves.
    pub(crate) fn data(&self) -> &Signals {
        self.base.as_deref().unwrap_or(self)
    }

    /// These signals for one movie to hold: they read the shared copy, and
    /// what they remember of reading it is the movie's own (another thread
    /// reads at other times, so it could not go on from there).
    pub(crate) fn view(&self) -> Signals {
        Signals {
            base: self.shared(),
            stand_in: self.stand_in.clone(),
            ..Signals::default()
        }
    }

    /// The copy the movies loaded from these signals share, made at the
    /// first; `None` when there is nothing to share. The maps are public
    /// and may have been edited since it was made, so it is compared, and
    /// made again when it no longer holds the same.
    fn shared(&self) -> Option<Arc<Signals>> {
        if self.base.is_some() {
            return self.base.clone();
        }
        let Signals {
            tracks,
            events,
            dropped,
            texts,
            ..
        } = self;
        if tracks.is_empty() && events.is_empty() && dropped.is_empty() && texts.is_empty() {
            return None;
        }
        // Compared without the lock, so that threads do not wait for each
        // other's look.
        let made = self.shared.lock().clone();
        if made.as_ref().is_some_and(|s| s.holds_the_same(self)) {
            return made;
        }
        drop(made);
        let mut shared = self.shared.lock();
        // Another thread may have made it meanwhile.
        if !shared.as_ref().is_some_and(|s| s.holds_the_same(self)) {
            *shared = None;
            *shared = Some(Arc::new(Signals {
                tracks: tracks.clone(),
                events: events.clone(),
                dropped: dropped.clone(),
                texts: texts.clone(),
                ..Signals::default()
            }));
        }
        shared.clone()
    }

    /// Whether the maps of `self` and `other` are the same bit for bit (a
    /// NaN is itself, 0 is not -0).
    fn holds_the_same(&self, other: &Signals) -> bool {
        let same = |a: &f64, b: &f64| a.to_bits() == b.to_bits();
        maps_same(&self.tracks, &other.tracks, |a, b| {
            a.interpolation == b.interpolation
                && a.samples.len() == b.samples.len()
                && a.samples
                    .iter()
                    .zip(&b.samples)
                    .all(|(a, b)| same(&a.0, &b.0) && same(&a.1, &b.1))
        }) && maps_same(&self.events, &other.events, |a, b| {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }) && maps_same(&self.dropped, &other.dropped, |a, b| {
            a.count == b.count && same(&a.last, &b.last)
        }) && maps_same(&self.texts, &other.texts, |a, b| {
            a.samples.len() == b.samples.len()
                && a.samples
                    .iter()
                    .zip(&b.samples)
                    .all(|(a, b)| same(&a.0, &b.0) && a.1 == b.1)
        })
    }

    /// About to be written: hold the maps here, not shared. They are moved
    /// when nothing else reads them, else copied, once.
    fn own(&mut self) {
        let Some(base) = self.base.take() else {
            return;
        };
        let base = Arc::try_unwrap(base).unwrap_or_else(|shared| Signals::clone(&shared));
        self.tracks = base.tracks;
        self.events = base.events;
        self.dropped = base.dropped;
        self.texts = base.texts;
    }

    /// The shared signals these read, if they do.
    #[cfg(test)]
    pub(crate) fn base(&self) -> Option<&Arc<Signals>> {
        self.base.as_ref()
    }

    /// Set `name` to a constant: what a live host does before each frame.
    pub fn set(&mut self, name: &str, value: f64) {
        self.own();
        if name == crate::audio::LEVEL || name.starts_with("audio.band.") {
            self.scan_memo = Default::default();
        }
        self.phase_memo.forget(name);
        self.peak_memo.forget(name);
        self.tracks.insert(name.to_string(), Track::constant(value));
    }

    /// Append a sample to `name` at time `t`: what a live host calls with
    /// each new reading, so the movie can read the signal's recent past
    /// (`signalago`, `signalseries`) and draw between readings. A sample
    /// earlier than the track's last replaces the track. The track keeps
    /// its newest [`Signals::MAX_RECORDED`] samples (it is cut back to that
    /// once it is a sixteenth over, so it may briefly hold a few more).
    pub fn record(&mut self, name: &str, t: f64, value: f64) {
        self.record_capped(name, t, value, Self::MAX_RECORDED);
    }

    fn record_capped(&mut self, name: &str, t: f64, value: f64, cap: usize) {
        self.own();
        // A level or band reading at or before the newest one changes
        // readings the beat scan may have decided on: it starts again.
        let again = self
            .tracks
            .get(name)
            .and_then(|tr| tr.samples.last())
            .is_some_and(|s| s.0 >= t);
        if again {
            if name == crate::audio::LEVEL || name.starts_with("audio.band.") {
                self.scan_memo = Default::default();
            }
            self.phase_memo.forget(name);
            self.peak_memo.forget(name);
        } else if name == crate::audio::LEVEL && !self.tracks.contains_key(name) {
            // The band peaks went on with no level, so none fell: judged
            // again now that there is one.
            self.peak_memo.forget(name);
        }
        let track = match self.tracks.get_mut(name) {
            Some(track) => track,
            None => self.tracks.entry(name.to_string()).or_default(),
        };
        if track.samples.last().is_some_and(|s| s.0 > t) {
            track.samples.clear();
        }
        track.interpolation = Interpolation::Linear;
        track.samples.push((t, value));
        prune(&mut track.samples, cap);
    }

    /// How many samples [`Signals::record`] keeps per signal.
    pub const MAX_RECORDED: usize = 100_000;

    /// How many samples a bank recorded with [`Signals::record_bank`] keeps
    /// in all, shared evenly by its members (each keeps at most
    /// [`Signals::MAX_RECORDED`]): 64 audio bands keep 15,625 samples each,
    /// two and a half minutes at 100 readings a second, in about 16 MB.
    pub const MAX_RECORDED_BANK: usize = 1_000_000;

    /// How many samples each member of a recorded bank of `n` keeps.
    pub fn bank_cap(n: usize) -> usize {
        (Self::MAX_RECORDED_BANK / n.max(1)).min(Self::MAX_RECORDED)
    }

    /// Set the bank `prefix` to constants: `values[k]` becomes the signal
    /// `prefix.k` (see [`bank_name`]). Members past `values.len()` are left
    /// as they are.
    pub fn set_bank(&mut self, prefix: &str, values: &[f64]) {
        for (k, v) in values.iter().enumerate() {
            self.set(&bank_name(prefix, k), *v);
        }
    }

    /// Record a reading of the bank `prefix` at time `t`: `values[k]` is
    /// appended to `prefix.k` as [`Signals::record`] would, except that the
    /// bank keeps [`Signals::bank_cap`] samples per member.
    pub fn record_bank(&mut self, prefix: &str, t: f64, values: &[f64]) {
        let cap = Self::bank_cap(values.len());
        for (k, v) in values.iter().enumerate() {
            self.record_capped(&bank_name(prefix, k), t, *v, cap);
        }
    }

    /// The values of `prefix.0` to `prefix.(n-1)` at time `t`, a missing
    /// member reading 0, as `/prefix n signalbank` gives them.
    pub fn bank(&self, prefix: &str, t: f64, n: usize) -> Vec<f64> {
        (0..n)
            .map(|k| self.value(&bank_name(prefix, k), t).unwrap_or(0.0))
            .collect()
    }

    pub fn value(&self, name: &str, t: f64) -> Option<f64> {
        self.data().tracks.get(name).map(|tr| tr.at(t))
    }

    /// `n` readings of `name` evenly spaced from `t0` to `t1` inclusive;
    /// `None` when there is no such signal.
    pub fn series(&self, name: &str, t0: f64, t1: f64, n: usize) -> Option<Vec<f64>> {
        let tr = self.data().tracks.get(name)?;
        Some(match n {
            0 => Vec::new(),
            1 => vec![tr.at(t1)],
            _ => (0..n)
                .map(|k| tr.at(t0 + (t1 - t0) * k as f64 / (n - 1) as f64))
                .collect(),
        })
    }

    /// Seconds since the most recent event at or before `t`, and how many
    /// events have happened by then. `None` when there has been none.
    ///
    /// Events a live host pushed past [`Signals::MAX_EVENTS`] are counted
    /// but no longer kept: the answer is exact at any time from the latest
    /// of them on; earlier, the answer is the one at that latest time
    /// (0 seconds since, every dropped event counted).
    pub fn last_event(&self, name: &str, t: f64) -> (Option<f64>, usize) {
        let (at, n) = self.last_event_at(name, t);
        (at.map(|a| (t - a).max(0.0)), n)
    }

    /// The time of the most recent event at or before `t`, and how many
    /// events have happened by then: which event `sinceevent` measures from.
    /// Events let go past [`Signals::MAX_EVENTS`] count as in
    /// [`Signals::last_event`]: before the latest of them, the answer is
    /// that latest one.
    pub(crate) fn last_event_at(&self, name: &str, t: f64) -> (Option<f64>, usize) {
        let data = self.data();
        let dropped = data.dropped.get(name);
        let kept = data
            .events
            .get(name)
            .map_or(0, |times| times.partition_point(|e| *e <= t));
        match (kept.checked_sub(1), dropped) {
            (Some(i), d) => (Some(data.events[name][i]), kept + d.map_or(0, |d| d.count)),
            (None, Some(d)) => (Some(d.last), d.count),
            (None, None) => (None, 0),
        }
    }

    /// How many events [`Signals::push_event`] keeps per track: about 1.5
    /// hours of audio onsets at their densest (20 a second), in 800 KB.
    pub const MAX_EVENTS: usize = 100_000;

    /// Add an event at time `t` to the track `name`: what a live host does
    /// when the viewer clicks or presses a key, or a live audio feed hears
    /// an onset. Times may arrive in any order.
    ///
    /// A track keeps its newest [`Signals::MAX_EVENTS`] events (cut back to
    /// that once it is a sixteenth over). The ones let go are still
    /// counted, so `eventcount` and `sinceevent` stay exact from the latest
    /// of them on (see [`Signals::last_event`]): a `run` widget's clock
    /// never wraps, so without the bound a feed of onsets would grow for as
    /// long as the page stays open. An event older than every kept one,
    /// once some were let go, is counted the same way. A host whose clock
    /// starts over (a looping widget) calls [`Signals::clear_events`] as it
    /// does.
    pub fn push_event(&mut self, name: &str, t: f64) {
        self.own();
        if let Some(d) = self.dropped.get_mut(name)
            && t <= d.last
        {
            d.count += 1;
            return;
        }
        let times = match self.events.get_mut(name) {
            Some(times) => times,
            None => self.events.entry(name.to_string()).or_default(),
        };
        let at = times.partition_point(|e| *e <= t);
        // An onset before the newest may change a beat the scan decided.
        if at < times.len() && name == crate::audio::ONSET {
            self.scan_memo = Default::default();
        }
        times.insert(at, t);
        let cut: Vec<f64> = prune(times, Self::MAX_EVENTS).collect();
        if let Some(&last) = cut.last() {
            let d = self.dropped.entry(name.to_string()).or_default();
            d.count += cut.len();
            d.last = d.last.max(last);
        }
    }

    /// Forget every event of the track `name` (a live host whose clock
    /// starts over, as a looping widget's does).
    pub fn clear_events(&mut self, name: &str) {
        self.own();
        if name == crate::audio::ONSET {
            self.scan_memo = Default::default();
        }
        self.events.remove(name);
        self.dropped.remove(name);
    }

    /// Read signals from CSV text: a header row naming the columns, the
    /// first of which is time in seconds; each other column is a signal.
    /// Empty cells are skipped, so signals can be sampled at different
    /// times. A column whose header ends in `!` is an event track instead:
    /// every row with a non-empty cell in it is an event at that row's time,
    /// and a column with none is the same as no column (#827).
    /// A column whose header ends in `$` is a text signal: each non-empty
    /// cell is its text from that row's time until the next one's (cut to
    /// [`Signals::MAX_TEXT`] bytes), and before the first there is none.
    /// In a file with a text column a cell may be quoted, `"Hello, world"`,
    /// with `""` for a quote inside; `""` alone is the empty text. A file
    /// with no text column is read as it always was: quotes mean nothing.
    ///
    /// ```
    /// let s = psanim::Signals::from_csv("t,level,beat!\n0,0.0,\n0.5,1.0,x\n1,0.5,\n").unwrap();
    /// assert_eq!(s.value("level", 0.25), Some(0.5));
    /// assert_eq!(s.last_event("beat", 0.75), (Some(0.25), 1));
    /// let s = psanim::Signals::from_csv("t,title$\n1,Intro\n4,\"Act one, scene two\"\n").unwrap();
    /// assert_eq!(s.text("title", 0.5), None);
    /// assert_eq!(s.text("title", 2.0), Some("Intro"));
    /// assert_eq!(s.text("title", 9.0), Some("Act one, scene two"));
    /// ```
    pub fn from_csv(text: &str) -> Result<Signals, String> {
        let mut lines = text
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'));
        let header: Vec<&str> = lines
            .next()
            .ok_or("signal file is empty")?
            .split(',')
            .map(str::trim)
            .collect();
        if header.len() < 2 {
            return Err("signal file needs a time column and at least one signal column".into());
        }
        // Quotes mean something only in a file with a text column, so a file
        // without one reads exactly as before text columns were added.
        let quoted = header.iter().skip(1).any(|h| h.ends_with('$'));
        let mut out = Signals::default();
        for (n, line) in lines.enumerate() {
            let cells: Vec<Cell> = if quoted {
                split_quoted(line).map_err(|e| format!("row {}: {e}", n + 2))?
            } else {
                line.split(',').map(|c| Cell::bare(c.trim())).collect()
            };
            let t: f64 = cells[0]
                .text
                .parse()
                .map_err(|_| format!("row {}: time '{}' is not a number", n + 2, cells[0].text))?;
            // `NaN` and `inf` parse, and are no place on a timeline.
            if !t.is_finite() {
                return Err(format!(
                    "row {}: time '{}' is not a finite number",
                    n + 2,
                    cells[0].text
                ));
            }
            for (name, cell) in header.iter().zip(&cells).skip(1) {
                // Empty is no value; `""` is the empty text in a text column.
                if cell.text.is_empty() && !(cell.quoted && name.ends_with('$')) {
                    continue;
                }
                let cell = &cell.text;
                if let Some(text) = name.strip_suffix('$') {
                    out.texts
                        .entry(text.to_string())
                        .or_default()
                        .samples
                        .push((t, Self::cut_text(cell).to_string()));
                } else if let Some(event) = name.strip_suffix('!') {
                    out.events.entry(event.to_string()).or_default().push(t);
                } else {
                    let v: f64 = cell.parse().map_err(|_| {
                        format!("row {}: '{cell}' in column '{name}' is not a number", n + 2)
                    })?;
                    out.tracks
                        .entry(name.to_string())
                        .or_default()
                        .samples
                        .push((t, v));
                }
            }
        }
        for track in out.tracks.values_mut() {
            track.samples.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        for events in out.events.values_mut() {
            events.sort_by(f64::total_cmp);
        }
        for track in out.texts.values_mut() {
            // Stable: of two texts at one time, the later row's holds.
            track.samples.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        Ok(out)
    }

    /// The most bytes a text signal keeps: a longer text is cut, at a
    /// character's boundary, to this many bytes or fewer.
    pub const MAX_TEXT: usize = 256;

    /// `text` cut to at most [`Signals::MAX_TEXT`] bytes, at a character's
    /// boundary.
    pub fn cut_text(text: &str) -> &str {
        let mut end = text.len().min(Self::MAX_TEXT);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        &text[..end]
    }

    /// Set the text signal `name` to `text` (cut to [`Signals::MAX_TEXT`]
    /// bytes), or with `None` forget it, so `textsignal` gives its default.
    /// It replaces a track the signal had (from a CSV), as [`Signals::set`]
    /// does for a number.
    pub fn set_text(&mut self, name: &str, text: Option<&str>) {
        self.own();
        match text {
            Some(t) => {
                let t = Self::cut_text(t);
                match self.texts.get_mut(name) {
                    // A live host sets its texts before every frame: no
                    // allocation when one has not changed.
                    Some(old)
                        if old.samples.len() == 1 && old.samples[0].0 == f64::NEG_INFINITY =>
                    {
                        if old.samples[0].1 != t {
                            t.clone_into(&mut old.samples[0].1);
                        }
                    }
                    Some(old) => *old = TextTrack::constant(t),
                    None => {
                        self.texts.insert(name.to_string(), TextTrack::constant(t));
                    }
                }
            }
            None => {
                self.texts.remove(name);
            }
        }
    }

    /// The text signal `name` at time `t`, if it has one then.
    pub fn text(&self, name: &str, t: f64) -> Option<&str> {
        self.data().texts.get(name).and_then(|tr| tr.at(t))
    }

    /// Merge `other` into this set; its entries replace same-named ones.
    pub fn extend(&mut self, mut other: Signals) {
        self.own();
        other.own();
        self.scan_memo = Default::default();
        self.phase_memo = Default::default();
        self.peak_memo = Default::default();
        self.tracks.extend(other.tracks);
        for name in other.events.keys().chain(other.dropped.keys()) {
            self.dropped.remove(name);
        }
        self.events.extend(other.events);
        self.dropped.extend(other.dropped);
        self.texts.extend(other.texts);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_events_insert_in_order_and_answer_at_any_time() {
        let mut s = Signals::default();
        s.push_event("click", 2.0);
        s.push_event("click", 1.0);
        assert_eq!(s.last_event("click", 1.5), (Some(0.5), 1));
        assert_eq!(s.last_event("click", 3.0), (Some(1.0), 2));
        for k in 1..=1000 {
            s.push_event("tick", k as f64);
        }
        // Earlier times still see exactly the events before them.
        assert_eq!(s.last_event("tick", 0.0), (None, 0));
        assert_eq!(s.last_event("tick", 10.5), (Some(0.5), 10));
        assert_eq!(s.last_event("tick", 1000.0), (Some(0.0), 1000));
        s.clear_events("tick");
        assert_eq!(s.last_event("tick", 1000.0), (None, 0));
    }

    #[test]
    fn a_live_event_track_is_bounded_and_still_counts_exactly() {
        let mut s = Signals::default();
        let n = Signals::MAX_EVENTS + Signals::MAX_EVENTS / 16 + 1;
        // Onsets at 20 a second, the most a producer gives.
        for k in 0..n {
            s.push_event("audio.onset", k as f64 * 0.05);
        }
        let kept = s.events["audio.onset"].len();
        assert_eq!(kept, Signals::MAX_EVENTS, "cut back to the cap");
        let d = s.dropped["audio.onset"];
        assert_eq!(d.count, n - kept);
        assert_eq!(d.last, (d.count - 1) as f64 * 0.05);
        // Exact from the latest dropped event on.
        let end = (n - 1) as f64 * 0.05;
        assert_eq!(s.last_event("audio.onset", end + 0.01).1, n);
        assert_eq!(s.last_event("audio.onset", d.last).1, d.count);
        let first_kept = d.count as f64 * 0.05;
        assert_eq!(s.last_event("audio.onset", first_kept).1, d.count + 1);
        // Earlier, the answer at the latest dropped event.
        assert_eq!(s.last_event("audio.onset", 0.0), (Some(0.0), d.count));
        // A late event older than every kept one is counted, not kept.
        s.push_event("audio.onset", 1.0);
        assert_eq!(s.dropped["audio.onset"].count, d.count + 1);
        assert_eq!(s.events["audio.onset"].len(), kept);
        assert_eq!(s.last_event("audio.onset", end + 0.01).1, n + 1);
        // Pushing on does not move the whole track each time: it is cut
        // once a sixteenth over, so it never holds more than that.
        for k in 0..1000 {
            s.push_event("audio.onset", end + 1.0 + k as f64 * 0.05);
            assert!(s.events["audio.onset"].len() <= kept + kept / 16);
        }
        // A wrap forgets the count too.
        s.clear_events("audio.onset");
        assert_eq!(s.last_event("audio.onset", 1e9), (None, 0));
        assert!(!s.dropped.contains_key("audio.onset"));
        // Merging a track replaces what was dropped of it.
        s.push_event("x", 1.0);
        s.dropped.insert(
            "x".into(),
            Dropped {
                count: 5,
                last: 0.5,
            },
        );
        let mut other = Signals::default();
        other.events.insert("x".into(), vec![2.0]);
        s.extend(other);
        assert_eq!(s.last_event("x", 3.0), (Some(1.0), 1));
    }

    #[test]
    fn a_bank_sets_records_and_reads_its_members() {
        let mut s = Signals::default();
        s.set_bank("audio.band", &[0.1, 0.2, 0.3]);
        assert_eq!(s.value("audio.band.1", 5.0), Some(0.2));
        // Members it was not given read 0; the first n are read in order.
        assert_eq!(s.bank("audio.band", 0.0, 4), vec![0.1, 0.2, 0.3, 0.0]);
        assert_eq!(s.bank("audio.band", 0.0, 2), vec![0.1, 0.2]);
        s.record_bank("audio.band", 1.0, &[1.0, 1.0, 1.0]);
        s.record_bank("audio.band", 2.0, &[0.0, 0.5, 1.0]);
        assert_eq!(s.bank("audio.band", 1.5, 3), vec![0.5, 0.75, 1.0]);
        // A bank's share of the million samples.
        assert_eq!(Signals::bank_cap(64), 15_625);
        assert_eq!(Signals::bank_cap(4), Signals::MAX_RECORDED);
        assert_eq!(Signals::bank_cap(0), Signals::MAX_RECORDED);
        let cap = Signals::bank_cap(64);
        let zeros = [0.0; 64];
        for k in 0..cap + cap / 16 + 1 {
            s.record_bank("big", k as f64 * 0.01, &zeros);
        }
        assert_eq!(s.tracks["big.0"].samples.len(), cap);
        assert_eq!(s.tracks["big.63"].samples.len(), cap);
        // A track recorded one value at a time keeps the larger window.
        for k in 0..cap + cap / 16 + 1 {
            s.record("one", k as f64, 0.0);
        }
        assert_eq!(s.tracks["one"].samples.len(), cap + cap / 16 + 1);
    }

    #[test]
    fn a_text_signal_is_cut_at_a_character_and_can_be_forgotten() {
        let mut s = Signals::default();
        assert_eq!(s.text("agents.label.0", 0.0), None);
        s.set_text("agents.label.0", Some("Find the feed code"));
        assert_eq!(s.text("agents.label.0", -1e9), Some("Find the feed code"));
        // 255 bytes of ASCII and a two-byte letter: the letter would end
        // past the cap, so it goes whole.
        let long = format!("{}é and more", "a".repeat(255));
        s.set_text("t", Some(&long));
        assert_eq!(s.text("t", 0.0), Some("a".repeat(255).as_str()));
        let exact = "é".repeat(128);
        s.set_text("t", Some(&exact));
        assert_eq!(s.text("t", 0.0).map(str::len), Some(256));
        s.set_text("t", Some(""));
        assert_eq!(s.text("t", 0.0), Some(""));
        s.set_text("t", None);
        assert_eq!(s.text("t", 0.0), None);
        // A merge carries texts, and a number of the same name is another signal.
        let mut other = Signals::default();
        other.set_text("x", Some("one"));
        s.set("x", 2.0);
        s.extend(other);
        assert_eq!(
            (s.text("x", 0.0), s.value("x", 0.0)),
            (Some("one"), Some(2.0))
        );
    }

    #[test]
    fn a_csv_text_column_holds_each_text_until_the_next() {
        let s = Signals::from_csv(
            "t, level, title$, beat!\n\
             2, 1, \"Act one, scene two\" , x\n\
             0, 0, , \n\
             1, , Intro,\n\
             3, , \"\",\n\
             4, , \"say \"\"hi\"\"\",\n\
             5, , bare \"quotes\" stay,\n",
        )
        .unwrap();
        // Before the first text there is none: `textsignal` gives its default.
        assert_eq!(s.text("title", 0.5), None);
        assert_eq!(s.text("title", 1.0), Some("Intro"));
        assert_eq!(s.text("title", 2.5), Some("Act one, scene two"));
        assert_eq!(s.text("title", 3.0), Some(""), "a quoted empty cell");
        assert_eq!(s.text("title", 4.0), Some("say \"hi\""));
        assert_eq!(s.text("title", 1e9), Some("bare \"quotes\" stay"));
        // The other columns read as ever, the comma inside quotes no column.
        assert_eq!(s.value("level", 1.5), Some(0.75));
        assert_eq!(s.last_event("beat", 9.0), (Some(7.0), 1));
        // A text is cut as a host's is.
        let long = format!("t,x$\n0,{}é\n", "a".repeat(255));
        let s = Signals::from_csv(&long).unwrap();
        assert_eq!(s.text("x", 0.0).map(str::len), Some(255));
        // A host's text replaces the file's track.
        let mut s = Signals::from_csv("t,title$\n1,Intro\n").unwrap();
        s.set_text("title", Some("Live"));
        assert_eq!(s.text("title", 0.0), Some("Live"));
        s.set_text("title", None);
        assert_eq!(s.text("title", 5.0), None);
        // Nor is a time off the end of every timeline a time (#883).
        for (time, row) in [("NaN", 2), ("inf", 3), ("-infinity", 3)] {
            let first = if row == 3 { "0,1\n" } else { "" };
            let e = Signals::from_csv(&format!("t,x\n{first}{time},1\n")).unwrap_err();
            assert_eq!(
                e,
                format!("row {row}: time '{time}' is not a finite number")
            );
        }
        // Quotes that do not close, or text after them, name the row.
        let e = Signals::from_csv("t,x$\n0,\"open\n").unwrap_err();
        assert!(e.contains("row 2") && e.contains("closing quote"), "{e}");
        let e = Signals::from_csv("t,x$\n0,a\n1,\"b\"c\n").unwrap_err();
        assert!(e.contains("row 3") && e.contains("'c'"), "{e}");
    }

    /// The parser as it was before text columns: a file without one must
    /// read exactly as it did, errors included.
    fn from_csv_before_texts(text: &str) -> Result<Signals, String> {
        let mut lines = text
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'));
        let header: Vec<&str> = lines
            .next()
            .ok_or("signal file is empty")?
            .split(',')
            .map(str::trim)
            .collect();
        if header.len() < 2 {
            return Err("signal file needs a time column and at least one signal column".into());
        }
        let mut out = Signals::default();
        for (n, line) in lines.enumerate() {
            let cells: Vec<&str> = line.split(',').map(str::trim).collect();
            let t: f64 = cells[0]
                .parse()
                .map_err(|_| format!("row {}: time '{}' is not a number", n + 2, cells[0]))?;
            for (name, cell) in header.iter().zip(&cells).skip(1) {
                if cell.is_empty() {
                    continue;
                }
                if let Some(event) = name.strip_suffix('!') {
                    out.events.entry(event.to_string()).or_default().push(t);
                } else {
                    let v: f64 = cell.parse().map_err(|_| {
                        format!("row {}: '{cell}' in column '{name}' is not a number", n + 2)
                    })?;
                    out.tracks
                        .entry(name.to_string())
                        .or_default()
                        .samples
                        .push((t, v));
                }
            }
        }
        for track in out.tracks.values_mut() {
            track.samples.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        for events in out.events.values_mut() {
            events.sort_by(f64::total_cmp);
        }
        Ok(out)
    }

    #[test]
    fn a_csv_without_a_text_column_reads_as_before() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let mut inputs: Vec<String> = [
            "gallery/buildfarm/day.csv",
            "gallery/catching-up/life-expectancy.csv",
            "widgets/abyss-session.csv",
            "widgets/pachinko-session.csv",
            "widgets/visualizers/fixture/music.csv",
        ]
        .iter()
        .map(|f| std::fs::read_to_string(format!("{root}/{f}")).unwrap())
        .collect();
        for odd in [
            "",
            "t\n0\n",
            "t,a\n0,1\nx,2\n",
            "t,a\n0,one\n",
            "t, a, b\n2, 4,\n0, 0, 7\n# comment\n1, , 9\n",
            // Quotes in a file with no text column mean nothing.
            "t,beat!\n0,\"x,y\"\n1,\"\n",
            "t,a\n0,\"1\"\n",
            "t,a,b!\n0,1,\"\"\n\"1\",2,x\n",
            "t,a\n0,1,2,3\n1\n",
            "t,a$b,c!d\n0,1,x\n",
        ] {
            inputs.push(odd.to_string());
        }
        for text in &inputs {
            assert_eq!(
                Signals::from_csv(text),
                from_csv_before_texts(text),
                "{}",
                &text[..text.len().min(80)]
            );
        }
    }

    #[test]
    fn dotted_audio_names_read_from_csv() {
        let s = Signals::from_csv(
            "t,audio.level,audio.band.0,audio.band.1,audio.onset!,audio.beat!\n\
             0,0,0.5,0.25,,\n0.5,1,1,0.5,x,x\n",
        )
        .unwrap();
        assert_eq!(s.value("audio.level", 0.25), Some(0.5));
        assert_eq!(s.bank("audio.band", 0.5, 2), vec![1.0, 0.5]);
        assert_eq!(s.last_event("audio.onset", 1.0), (Some(0.5), 1));
        assert_eq!(s.last_event("audio.beat", 1.0), (Some(0.5), 1));
    }

    #[test]
    fn track_interpolates_and_clamps() {
        let tr = Track {
            samples: vec![(1.0, 10.0), (2.0, 20.0), (4.0, 0.0)],
            ..Default::default()
        };
        assert_eq!(tr.at(0.0), 10.0);
        assert_eq!(tr.at(1.0), 10.0);
        assert_eq!(tr.at(1.5), 15.0);
        assert_eq!(tr.at(2.0), 20.0);
        assert_eq!(tr.at(3.0), 10.0);
        assert_eq!(tr.at(9.0), 0.0);
        let step = Track {
            interpolation: Interpolation::Step,
            ..tr
        };
        assert_eq!(step.at(1.99), 10.0);
        assert_eq!(step.at(2.0), 20.0);
        assert_eq!(Track::default().at(1.0), 0.0);
        assert_eq!(Track::constant(3.5).at(-100.0), 3.5);
    }

    #[test]
    fn recorded_samples_interpolate_and_series_spans_the_window() {
        let mut s = Signals::default();
        s.record("cpu", 1.0, 10.0);
        s.record("cpu", 2.0, 30.0);
        assert_eq!(s.value("cpu", 1.5), Some(20.0));
        assert_eq!(s.value("cpu", 5.0), Some(30.0));
        assert_eq!(
            s.series("cpu", 1.0, 2.0, 5),
            Some(vec![10.0, 15.0, 20.0, 25.0, 30.0])
        );
        assert_eq!(s.series("cpu", 0.0, 2.0, 1), Some(vec![30.0]));
        assert_eq!(s.series("nope", 0.0, 1.0, 3), None);
        // Going back in time starts the track again.
        s.record("cpu", 0.5, 7.0);
        assert_eq!(s.value("cpu", 3.0), Some(7.0));
        // A constant set by `set` is the track's first sample, at time 0.
        s.set("x", 4.0);
        s.record("x", 1.0, 6.0);
        assert_eq!(s.value("x", 0.5), Some(5.0));
    }

    #[test]
    fn events_count_and_age() {
        let mut s = Signals::default();
        s.events.insert("beat".into(), vec![0.5, 1.0, 1.5]);
        assert_eq!(s.last_event("beat", 0.2), (None, 0));
        assert_eq!(s.last_event("beat", 0.5), (Some(0.0), 1));
        assert_eq!(s.last_event("beat", 1.25), (Some(0.25), 2));
        assert_eq!(s.last_event("nope", 1.0), (None, 0));
    }

    #[test]
    fn csv_errors_name_the_row() {
        assert!(Signals::from_csv("").is_err());
        assert!(Signals::from_csv("t\n0\n").is_err());
        let e = Signals::from_csv("t,a\n0,1\nx,2\n").unwrap_err();
        assert!(e.contains("row 3"), "{e}");
        let e = Signals::from_csv("t,a\n0,one\n").unwrap_err();
        assert!(e.contains("column 'a'"), "{e}");
    }

    #[test]
    fn csv_sparse_columns_and_unsorted_rows() {
        let s = Signals::from_csv("t, a, b\n2, 4,\n0, 0, 7\n# comment\n1, , 9\n").unwrap();
        assert_eq!(s.value("a", 1.0), Some(2.0));
        assert_eq!(s.value("b", 0.5), Some(8.0));
        assert_eq!(s.value("c", 0.5), None);
    }

    fn a_ramp() -> Signals {
        Signals::from_csv("t,level,odd,beat!,title$\n0,0.0,NaN,x,One\n1,0.5,1,x,\n2,1.0,2,,Two\n")
            .unwrap()
    }

    /// #775: every movie reads one copy, a NaN in it or not, and the
    /// answers are those of the signals themselves.
    #[test]
    fn views_of_the_same_signals_share_one_copy() {
        let s = a_ramp();
        let (a, b) = (s.view(), s.view());
        let base = a.base().unwrap();
        assert!(Arc::ptr_eq(base, b.base().unwrap()));
        assert!(a.tracks.is_empty() && a.events.is_empty() && a.texts.is_empty());
        // A clone made since shares it, and so do a view's own copies.
        let mut stopped = s.clone();
        stopped.stand_in = Some(("beat".into(), 5.0));
        for v in [stopped.view(), a.clone(), a.view()] {
            assert!(Arc::ptr_eq(base, v.base().unwrap()));
        }
        assert_eq!(stopped.view().stand_in, stopped.stand_in);
        assert_eq!(a.value("level", 1.5), Some(0.75));
        assert_eq!(a.series("level", 0.0, 2.0, 3), Some(vec![0.0, 0.5, 1.0]));
        assert_eq!(a.last_event("beat", 1.5), (Some(0.5), 2));
        assert_eq!(a.text("title", 3.0), Some("Two"));
        // The copy shares nothing on, so none outlives its movies.
        assert!(base.shared.lock().is_none());
        // Nothing to share: nothing is made.
        assert!(Signals::default().view().base().is_none());
    }

    /// The maps are public: a movie loaded after one was edited reads the
    /// edit, and one loaded before does not.
    #[test]
    fn signals_edited_after_a_view_are_shared_anew() {
        let mut s = a_ramp();
        let old = s.view();
        s.tracks.get_mut("level").unwrap().samples[1].1 = 0.25;
        let new = s.view();
        assert_eq!(old.value("level", 1.0), Some(0.5));
        assert_eq!(new.value("level", 1.0), Some(0.25));
        let edits: [fn(&mut Signals); 6] = [
            |s| s.tracks.get_mut("level").unwrap().interpolation = Interpolation::Step,
            |s| s.tracks.get_mut("level").unwrap().samples[0].1 = -0.0,
            |s| s.events.get_mut("beat").unwrap()[0] = 0.5,
            |s| s.texts.get_mut("title").unwrap().samples[0].1.push('!'),
            |s| s.dropped.entry("beat".into()).or_default().count = 3,
            |s| drop(s.tracks.remove("odd")),
        ];
        for edit in edits {
            let before = s.view();
            edit(&mut s);
            let after = s.view();
            assert!(!Arc::ptr_eq(before.base().unwrap(), after.base().unwrap()));
            assert!(after.base().unwrap().holds_the_same(&s));
        }
    }

    /// A live host's writes stay in its movie, and copy the shared signals
    /// once at most: not at all when no one else reads them.
    #[test]
    fn a_write_leaves_the_shared_copy_as_it_was() {
        let writes: [fn(&mut Signals); 7] = [
            |s| s.set("level", 9.0),
            |s| s.record("level", 3.0, 9.0),
            |s| s.record_bank("bank", 3.0, &[9.0]),
            |s| s.push_event("beat", 3.0),
            |s| s.clear_events("beat"),
            |s| s.set_text("title", None),
            |s| s.extend(Signals::from_csv("t,level\n0,9\n").unwrap()),
        ];
        for write in writes {
            let mut plain = a_ramp();
            let s = a_ramp();
            let (mut live, other) = (s.view(), s.view());
            write(&mut live);
            write(&mut plain);
            assert!(live.base().is_none());
            assert!(live.holds_the_same(&plain), "the rest is kept");
            assert!(other.data().holds_the_same(&a_ramp()));
            assert!(s.holds_the_same(&a_ramp()));
        }
        let s = a_ramp();
        let mut last = s.view();
        let at = last.data().tracks["level"].samples.as_ptr();
        drop(s);
        last.push_event("beat", 3.0);
        assert_eq!(last.tracks["level"].samples.as_ptr(), at, "moved");
    }
}
