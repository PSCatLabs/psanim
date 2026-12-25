//! The sound under a contact sheet's frames: `psanim sheet --audio`.
//!
//! An agent judges motion from a sheet and cannot hear. Under each row of
//! frames goes a strip of the sound over the time the row spans: its
//! loudness as a waveform, a tick under the middle of each frame, and marks
//! where the beats, onsets and `/Cues` fall. A mark left of a frame's tick
//! comes before that frame.
//!
//! PSCat's sheet has no slot for a picture under a whole row, so the sheet
//! leaves room there (`sheet::compose_with_room`) and this draws into it.
//! Each kind of mark has its own lane and its own shape, so two at one
//! moment (a beat and its onset) both show, and none depends on its colour.

use psanim::sheet::{self, Placed, PlacedRow, Still};
use psanim::signals::Track;
use psanim::{Meta, Signals, audio};
use pscat::Page;
use pscat::sheet::text_strip;

/// White between a row's captions and its strip.
const GAP: u32 = 5;
/// The lanes' heights, top to bottom: the frames' ticks, the beats' heads,
/// the waveform, then one lane for each other kind of mark.
const TICKS: u32 = 10;
const HEADS: u32 = 11;
const WAVE: u32 = 40;
const LANE: u32 = 11;
/// The lane that says how much time lies between two frames, on a sheet
/// whose frames are not evenly spaced.
const STEPS: u32 = 14;
/// Half the width of a mark's head.
const HALF: f64 = 4.0;
/// Seconds either side of a frame that has no neighbour in time.
const ALONE: f64 = 0.25;

type Rgb = [u8; 3];
const GROUND: Rgb = [240, 242, 245];
const SOUND: Rgb = [150, 160, 175];
const FRAME: Rgb = [20, 20, 20];

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    /// Points up, at the frame above.
    Up,
    /// Points down, with a line through the waveform.
    Down,
    Ring,
    Diamond,
    Square,
}

struct Marks {
    label: String,
    shape: Shape,
    rgb: Rgb,
    times: Vec<f64>,
}

/// What a sheet's strips show.
pub struct Sound {
    /// The level over time, and the amplitude of its loudest moment.
    level: Option<(Track, f64)>,
    beats: Option<Marks>,
    /// The kinds with a lane of their own under the waveform.
    lanes: Vec<Marks>,
    duration: f64,
}

impl Sound {
    /// The sound among a movie's signals, with `events` (`--events NAME`)
    /// marked too. `None` when there is none, so no strip: the sheet is then
    /// the one it always was.
    pub fn of(
        signals: &Signals,
        meta: &Meta,
        events: Option<&(String, Vec<f64>)>,
    ) -> Option<Sound> {
        let track = |name: &str| signals.events.get(name).filter(|t| !t.is_empty()).cloned();
        let level = signals
            .tracks
            .get(audio::LEVEL)
            .filter(|t| !t.samples.is_empty());
        let (beats, onsets) = (track(audio::BEAT), track(audio::ONSET));
        if level.is_none() && beats.is_none() && onsets.is_none() && events.is_none() {
            return None;
        }
        let mut lanes = Vec::new();
        let mut lane = |label: &str, shape, rgb, times| {
            lanes.push(Marks {
                label: label.to_string(),
                shape,
                rgb,
                times,
            });
        };
        if let Some(times) = onsets {
            lane("onset", Shape::Ring, [30, 90, 200], times);
        }
        if !meta.cues.is_empty() {
            let mut times: Vec<f64> = meta.cues.iter().map(|c| c.t).collect();
            times.sort_by(f64::total_cmp);
            lane("cue", Shape::Diamond, [20, 120, 70], times);
        }
        // A track with no lane yet: beats and onsets have one, and so have
        // all the cues, unless the signals have a track of that name.
        let ours = |name: &str| signals.events.contains_key(name);
        if let Some((name, times)) = events
            && !times.is_empty()
            && !match name.as_str() {
                audio::BEAT | audio::ONSET => ours(name),
                crate::events::CUES => !ours(name),
                _ => false,
            }
        {
            lane(name, Shape::Square, [140, 60, 160], times.clone());
        }
        Some(Sound {
            level: level.map(|t| {
                let loudest = t.samples.iter().map(|s| amplitude(s.1)).fold(0.0, f64::max);
                (t.clone(), loudest)
            }),
            beats: beats.map(|times| Marks {
                label: "beat".into(),
                shape: Shape::Down,
                rgb: [200, 40, 30],
                times,
            }),
            lanes,
            duration: meta.duration,
        })
    }

    fn kinds(&self) -> impl Iterator<Item = &Marks> {
        self.beats.iter().chain(&self.lanes)
    }

    /// The contact sheet of `stills` (as `sheet::compose` lays it out) with
    /// the strips under its rows. `note` is a line for the header.
    pub fn sheet(
        &self,
        stills: &[Still],
        columns: usize,
        thumb: u32,
        title: &str,
        note: Option<&str>,
        matte: [u8; 3],
    ) -> Result<Page, String> {
        let times: Vec<f64> = stills.iter().map(|s| s.time).collect();
        let mut placed = sheet::compose_with_room(
            stills,
            &sheet::captions(stills),
            columns,
            thumb,
            Some(&self.header(title, note)?),
            matte,
            self.room(&times),
        )?;
        self.draw(&mut placed, &times)?;
        Ok(placed.page)
    }

    /// The room a row needs under its captions for frames at `times`.
    fn room(&self, times: &[f64]) -> u32 {
        let steps = if uneven(times) { STEPS } else { 0 };
        GAP + TICKS + HEADS + WAVE + LANE * self.lanes.len() as u32 + steps
    }

    /// The sheet's header: its title, and under it what the strips' marks
    /// mean.
    fn header(&self, title: &str, note: Option<&str>) -> Result<Page, String> {
        let text = |t: &str, px, bold| -> Result<Option<Page>, String> {
            text_strip(t, px, bold).map_err(|e| e.to_string())
        };
        let title = text(title, 16, true)?;
        let frame = Marks {
            label: "frame shown".into(),
            shape: Shape::Up,
            rgb: FRAME,
            times: Vec::new(),
        };
        let mut entries: Vec<(Option<&Marks>, Option<Page>)> = Vec::new();
        for m in std::iter::once(&frame).chain(self.kinds()) {
            entries.push((Some(m), text(&m.label, 12, false)?));
        }
        if self.level.is_some() {
            // Read over windows of about 45 ms, it swells ahead of a hit.
            let label = if self.kinds().next().is_some() {
                "loudness (smoothed: time it by the marks)"
            } else {
                "loudness (smoothed)"
            };
            entries.push((None, text(label, 12, false)?));
        }
        let note = match note {
            Some(n) => text(n, 12, false)?,
            None => None,
        };
        const KEY: u32 = 14;
        const APART: u32 = 16;
        let size = |p: &Option<Page>| p.as_ref().map_or((0, 0), |p| (p.width(), p.height()));
        let top = size(&title).1 + 4;
        let high = entries.iter().map(|e| size(&e.1).1).max().unwrap_or(0);
        let wide: u32 = entries.iter().map(|e| KEY + size(&e.1).0 + APART).sum();
        let width = wide.max(size(&title).0).max(size(&note).0);
        let height = top + high + size(&note).1;
        let mut page = Page::from_premultiplied_rgba8(
            width,
            height,
            vec![255; width as usize * height as usize * 4],
        )
        .ok_or("the sheet's header is not a usable size")?;
        let mut ink = Ink::on(&mut page);
        if let Some(t) = &title {
            ink.picture(0, 0, t);
        }
        let mut x = 0;
        for (m, label) in &entries {
            let (cx, cy) = (f64::from(x) + 5.5, f64::from(top) + f64::from(high) / 2.0);
            match m {
                Some(m) => ink.head(m.shape, cx, cy, m.rgb),
                None => ink.fill([cx - 5.0, cy - 4.0, cx + 5.0, cy + 4.0], SOUND, |x, y| {
                    (y - cy).abs() < 4.0 - (x - cx).abs() * 0.6
                }),
            }
            if let Some(l) = label {
                ink.picture(x + KEY, top, l);
                x += KEY + l.width() + APART;
            }
        }
        if let Some(n) = &note {
            ink.picture(0, top + high, n);
        }
        Ok(page)
    }

    /// Draw every row's strip into the room `placed` left. `times` are the
    /// frames' times, in the sheet's order.
    fn draw(&self, placed: &mut Placed, times: &[f64]) -> Result<(), String> {
        let labelled = uneven(times);
        let mut k = 0;
        for row in &placed.rows {
            let pieces = pieces(row, k, times);
            let mut ink = Ink::on(&mut placed.page);
            self.draw_row(&mut ink, row, &pieces, &times[k..k + row.thumbs.len()]);
            if labelled {
                let y = row.room_y + self.room(times) - STEPS;
                for p in pieces.iter().filter(|p| p.between) {
                    let dt = p.t1 - p.t0;
                    let text = if dt < 0.0995 {
                        format!("{dt:.3} s")
                    } else {
                        format!("{dt:.2} s")
                    };
                    if let Some(l) = text_strip(&text, 11, false).map_err(|e| e.to_string())?
                        && f64::from(l.width()) < p.x1 - p.x0 - 6.0
                    {
                        let mid = (p.x0 + p.x1 - f64::from(l.width())) / 2.0;
                        ink.picture(mid.round() as u32, y, &l);
                    }
                }
            }
            k += row.thumbs.len();
        }
        Ok(())
    }

    fn draw_row(&self, ink: &mut Ink, row: &PlacedRow, pieces: &[Piece], ticks: &[f64]) {
        let top = f64::from(row.room_y + GAP);
        let wave = top + f64::from(TICKS + HEADS);
        let (mid, half) = (wave + f64::from(WAVE) / 2.0, f64::from(WAVE) / 2.0 - 1.0);
        let below = wave + f64::from(WAVE);
        let foot = below + f64::from(LANE * self.lanes.len() as u32);
        for p in pieces {
            // The film's own time only: nothing before it starts or after.
            let (a, b) = (p.x_of(p.t0.max(0.0)), p.x_of(p.t1.min(self.duration)));
            if a >= b {
                continue;
            }
            ink.fill([a, wave, b, foot], GROUND, |x, _| x >= a && x < b);
            let Some((level, loudest)) = &self.level else {
                ink.fill([a, mid - 0.5, b, mid + 0.5], SOUND, |_, _| true);
                continue;
            };
            for x in a.floor() as i64..b.ceil() as i64 {
                let (x0, x1) = (x as f64, x as f64 + 1.0);
                let amp = loudest_between(level, p.t_of(x0), p.t_of(x1));
                let h = (half * amp / loudest.max(1e-9)).max(0.5);
                let clip = [x0.max(a), mid - h, x1.min(b), mid + h];
                ink.fill(clip, SOUND, |_, _| true);
            }
        }
        // The frames' ticks, dotted through the waveform so that a beat's
        // solid line on the same frame still shows.
        for ((x, w), _) in row.thumbs.iter().zip(ticks) {
            let x = f64::from(*x) + f64::from(*w) / 2.0;
            ink.head(Shape::Up, x, top + f64::from(TICKS) / 2.0, FRAME);
            let mut y = top + f64::from(TICKS);
            while y < foot {
                ink.fill([x - 0.5, y, x + 0.5, (y + 2.0).min(foot)], FRAME, |_, _| {
                    true
                });
                y += 4.0;
            }
        }
        if let Some(beats) = &self.beats {
            let y = top + f64::from(TICKS) + f64::from(HEADS) / 2.0;
            self.draw_marks(ink, beats, pieces, y, |ink, x, crowded| {
                let w = if crowded { 0.5 } else { 1.0 };
                ink.fill([x - w, y, x + w, below], beats.rgb, |_, _| true);
            });
        }
        for (k, lane) in self.lanes.iter().enumerate() {
            let y = below + f64::from(LANE) * (k as f64 + 0.5);
            self.draw_marks(ink, lane, pieces, y, |ink, x, _| {
                let up = [x - 0.5, y - f64::from(LANE) / 2.0, x + 0.5, y - HALF + 1.0];
                ink.fill(up, lane.rgb, |_, _| true);
            });
        }
    }

    /// One kind's marks along a row: a stem each, and a head where there is
    /// room beside the last one. All the row's stems are of one weight, thin
    /// where some have no head: a heavier line would read as a stronger beat.
    fn draw_marks(
        &self,
        ink: &mut Ink,
        marks: &Marks,
        pieces: &[Piece],
        y: f64,
        stem: impl Fn(&mut Ink, f64, bool),
    ) {
        let mut at = Vec::new();
        for p in pieces {
            // A moment on the join of two pieces, or of two rows, belongs to
            // the later one.
            let from = marks.times.partition_point(|t| *t < p.t0);
            at.extend(
                marks.times[from..]
                    .iter()
                    .take_while(|t| **t < p.t1)
                    .filter(|t| (0.0..self.duration).contains(*t))
                    .map(|t| p.x_of(*t)),
            );
        }
        let wide = 2.0 * HALF + 1.0;
        let crowded = at.windows(2).any(|w| w[1] - w[0] < wide);
        for x in &at {
            stem(ink, *x, crowded);
        }
        let mut last = f64::NEG_INFINITY;
        for x in at {
            if x - last >= wide {
                ink.head(marks.shape, x, y, marks.rgb);
                last = x;
            }
        }
    }
}

/// The amplitude a level stands for: the contract's scale is in decibels,
/// on which a hit is a gentle bump; a waveform shows amplitude.
fn amplitude(level: f64) -> f64 {
    if level <= 0.0 {
        0.0
    } else {
        10f64.powf((1.0 - level.min(1.0)) * audio::FLOOR_DB / 20.0)
    }
}

/// The largest amplitude of `level` from `t0` to `t1`.
fn loudest_between(level: &Track, t0: f64, t1: f64) -> f64 {
    let s = &level.samples;
    let from = s.partition_point(|s| s.0 < t0);
    s[from..]
        .iter()
        .take_while(|s| s.0 <= t1)
        .map(|s| s.1)
        .chain([level.at(t0), level.at(t1)])
        .map(amplitude)
        .fold(0.0, f64::max)
}

/// A stretch of a row's strip where time runs evenly from left to right.
struct Piece {
    x0: f64,
    x1: f64,
    t0: f64,
    t1: f64,
    /// From one frame's tick to the next one's.
    between: bool,
}

impl Piece {
    fn x_of(&self, t: f64) -> f64 {
        self.x0 + (self.x1 - self.x0) * ((t - self.t0) / (self.t1 - self.t0)).clamp(0.0, 1.0)
    }

    fn t_of(&self, x: f64) -> f64 {
        self.t0 + (self.t1 - self.t0) * ((x - self.x0) / (self.x1 - self.x0)).clamp(0.0, 1.0)
    }
}

/// The steps between frames, where time goes on from one to the next.
fn steps(times: &[f64]) -> impl Iterator<Item = f64> + '_ {
    times.windows(2).map(|w| w[1] - w[0]).filter(|d| *d > 0.0)
}

/// Whether one step between frames is clearly longer than another, so the
/// strip's scale changes from frame to frame.
fn uneven(times: &[f64]) -> bool {
    let (lo, hi) = steps(times).fold((f64::MAX, 0.0), |(lo, hi): (f64, f64), d| {
        (lo.min(d), hi.max(d))
    });
    hi > lo * 1.25
}

/// A row's strip as pieces, `first` being the index of its first frame in
/// `times`. A frame's tick is under its middle, and time runs evenly from a
/// tick to the next. A row starts half way from the frame before it and
/// stops half way to the next row's first, so the strips miss nothing. Where
/// the next frame is not later (a loop's join) the strip breaks.
fn pieces(row: &PlacedRow, first: usize, times: &[f64]) -> Vec<Piece> {
    let step = |k: usize| -> Option<f64> {
        let d = times.get(k + 1)? - times[k];
        (d > 0.0).then_some(d)
    };
    let before = |k: usize| k.checked_sub(1).and_then(step);
    // Half way to a neighbour, as far as to the other one where that is
    // missing. A row's end and the next one's start are the same number.
    let half = |a: usize| (times[a] + times[a + 1]) / 2.0;
    let from = |k: usize| match before(k) {
        Some(_) => half(k - 1),
        None => times[k] - step(k).map_or(ALONE, |d| d / 2.0),
    };
    let to = |k: usize| match step(k) {
        Some(_) => half(k),
        None => times[k] + before(k).map_or(ALONE, |d| d / 2.0),
    };
    let middle = |c: usize| f64::from(row.thumbs[c].0) + f64::from(row.thumbs[c].1) / 2.0;
    let n = row.thumbs.len();
    let mut out = Vec::new();
    let mut push = |x0: f64, x1: f64, t0: f64, t1: f64, between: bool| {
        out.push(Piece {
            x0,
            x1,
            t0,
            t1,
            between,
        });
    };
    for c in 0..n {
        let (k, x) = (first + c, middle(c));
        // Half way to the neighbour's middle, a column's width where there
        // is no neighbour in the row.
        let pitch = if n > 1 {
            middle(1) - middle(0)
        } else {
            f64::from(row.thumbs[0].1) + 16.0
        };
        let broken = c > 0 && before(k).is_none();
        if c == 0 || broken {
            let gap = if broken { 3.0 } else { 0.0 };
            push(
                (x - pitch / 2.0 + gap).max(0.0),
                x,
                from(k),
                times[k],
                false,
            );
        }
        if c + 1 < n && step(k).is_some() {
            push(x, middle(c + 1), times[k], times[k + 1], true);
        } else {
            let gap = if c + 1 < n { 3.0 } else { 0.0 };
            push(x, x + pitch / 2.0 - gap, times[k], to(k), false);
        }
    }
    out
}

/// Drawing on an opaque page.
struct Ink<'a> {
    w: usize,
    h: usize,
    px: &'a mut [u8],
}

impl<'a> Ink<'a> {
    fn on(page: &'a mut Page) -> Ink<'a> {
        Ink {
            w: page.width() as usize,
            h: page.height() as usize,
            px: page.premultiplied_rgba8_mut(),
        }
    }

    /// Paint `rgb` where `inside` holds in the box `[x0, y0, x1, y1]`, its
    /// edges smoothed (four samples a side in each pixel).
    fn fill(&mut self, area: [f64; 4], rgb: Rgb, inside: impl Fn(f64, f64) -> bool) {
        let [x0, y0, x1, y1] = area;
        let span = |lo: f64, hi: f64, max: usize| {
            lo.floor().clamp(0.0, max as f64) as usize..hi.ceil().clamp(0.0, max as f64) as usize
        };
        for y in span(y0, y1, self.h) {
            for x in span(x0, x1, self.w) {
                let mut hits = 0u32;
                for s in 0..16 {
                    let sx = x as f64 + (f64::from(s % 4) + 0.5) / 4.0;
                    let sy = y as f64 + (f64::from(s / 4) + 0.5) / 4.0;
                    if sx >= x0 && sx < x1 && sy >= y0 && sy < y1 && inside(sx, sy) {
                        hits += 1;
                    }
                }
                let at = (y * self.w + x) * 4;
                for (d, c) in self.px[at..at + 3].iter_mut().zip(rgb) {
                    *d = ((u32::from(*d) * (16 - hits) + u32::from(c) * hits + 8) / 16) as u8;
                }
            }
        }
    }

    /// A mark's head, its middle at (`cx`, `cy`).
    fn head(&mut self, shape: Shape, cx: f64, cy: f64, rgb: Rgb) {
        let r = HALF;
        let area = [cx - r, cy - r, cx + r, cy + r];
        self.fill(area, rgb, |x, y| {
            let (dx, dy) = ((x - cx).abs(), y - cy);
            match shape {
                Shape::Up => dx <= (dy + r) / 2.0,
                Shape::Down => dx <= (r - dy) / 2.0,
                Shape::Ring => (2.2..=r).contains(&dx.hypot(dy)),
                Shape::Diamond => dx + dy.abs() <= r,
                Shape::Square => dx <= r - 0.5 && dy.abs() <= r - 0.5,
            }
        });
    }

    /// Copy an opaque picture with its top-left at (`x`, `y`), cut to the
    /// page.
    fn picture(&mut self, x: u32, y: u32, p: &Page) {
        let (x, y) = (x as usize, y as usize);
        let (w, from) = (p.width() as usize, p.premultiplied_rgba8());
        let wide = w.min(self.w.saturating_sub(x));
        for r in 0..(p.height() as usize).min(self.h.saturating_sub(y)) {
            let (d, s) = (((y + r) * self.w + x) * 4, r * w * 4);
            self.px[d..d + wide * 4].copy_from_slice(&from[s..s + wide * 4]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: Rgb = [200, 40, 30];
    const RING: Rgb = [30, 90, 200];

    fn row(thumbs: usize) -> PlacedRow {
        PlacedRow {
            thumbs: (0..thumbs as u32).map(|c| (13 + c * 116, 100)).collect(),
            room_y: 0,
        }
    }

    fn sound(beats: &[f64], onsets: &[f64]) -> Sound {
        let marks = |shape, rgb, times: &[f64]| Marks {
            label: String::new(),
            shape,
            rgb,
            times: times.to_vec(),
        };
        Sound {
            level: None,
            beats: Some(marks(Shape::Down, LINE, beats)),
            lanes: vec![marks(Shape::Ring, RING, onsets)],
            duration: 10.0,
        }
    }

    #[test]
    fn a_track_named_cues_is_not_taken_for_the_movies_cues() {
        let film = "<< /Size [64 48] /Duration 4 /Cues [ [ 1 /thud ] ] >> animation
            /scene { } def";
        let movie = psanim::Movie::load(film, &psanim::Options::default()).unwrap();
        let mut signals = Signals::default();
        let lanes = |signals: &Signals, times: &[f64]| -> Vec<(String, Vec<f64>)> {
            let events = (crate::events::CUES.to_string(), times.to_vec());
            let sound = Sound::of(signals, movie.meta(), Some(&events)).unwrap();
            let lane = |m: &Marks| (m.label.clone(), m.times.clone());
            sound.lanes.iter().map(lane).collect()
        };
        assert_eq!(lanes(&signals, &[1.0]), [("cue".to_string(), vec![1.0])]);
        signals.events.insert("cues".into(), vec![2.0, 3.0]);
        assert_eq!(
            lanes(&signals, &[2.0, 3.0]),
            [
                ("cue".to_string(), vec![1.0]),
                ("cues".into(), vec![2.0, 3.0])
            ]
        );
    }

    /// The columns of `page` that hold `rgb` itself, run together.
    fn columns(page: &Page, rgb: Rgb) -> Vec<u32> {
        let (w, px) = (page.width(), page.rgba8());
        let has = |x: u32| {
            (0..page.height()).any(|y| {
                let at = ((y * w + x) * 4) as usize;
                px[at..at + 3] == rgb
            })
        };
        let hit: Vec<u32> = (0..w).filter(|x| has(*x)).collect();
        hit.chunk_by(|a, b| a + 1 == *b)
            .map(|run| (run[0] + run[run.len() - 1]).div_ceil(2))
            .collect()
    }

    fn drawn(s: &Sound, rows: Vec<PlacedRow>, times: &[f64]) -> Page {
        let mut placed = Placed {
            page: Page::blank(480, 400).unwrap(),
            rows,
        };
        s.draw(&mut placed, times).unwrap();
        placed.page
    }

    #[test]
    fn rows_cover_all_the_time_between_them() {
        // Unevenly spaced frames, two rows: the second starts where the
        // first stops, half way between the frames either side.
        let times = [0.0, 0.1, 1.0, 1.1, 3.0, 3.1];
        let a = pieces(&row(4), 0, &times);
        let b = pieces(&row(2), 4, &times);
        for p in [&a, &b] {
            assert!(
                p.windows(2)
                    .all(|w| w[0].t1 == w[1].t0 && w[0].x1 == w[1].x0)
            );
        }
        let (end, start) = (a.last().unwrap().t1, b[0].t0);
        assert!((end - 2.05).abs() < 1e-9 && (end - start).abs() < 1e-9);
        // A tick is under the middle of its frame.
        assert!(a.iter().any(|p| p.x0 == 63.0 && p.t0 == 0.0));
        assert!(a.iter().any(|p| p.x1 == 63.0 + 116.0 && p.t1 == 0.1));
    }

    #[test]
    fn a_step_back_in_time_breaks_the_strip() {
        // A loop's join, and one frame alone.
        let p = pieces(&row(4), 0, &[9.8, 9.9, 0.0, 0.1]);
        let k = p.windows(2).position(|w| w[0].t1 != w[1].t0).unwrap();
        assert!(p[k + 1].x0 - p[k].x1 >= 6.0);
        assert!((p[k].t1 - 9.95).abs() < 1e-9 && (p[k + 1].t0 + 0.05).abs() < 1e-9);
        let one = pieces(&row(1), 0, &[2.0]);
        assert_eq!((one[0].t0, one[1].t1), (1.75, 2.25));
    }

    #[test]
    fn marks_fall_between_the_frames_they_fall_between() {
        // Ticks at x = 63, 179, 295 and 411. A beat on the second frame
        // (with its onset), one half way to the next.
        let times = [1.0, 1.1, 1.2, 1.3];
        let page = drawn(&sound(&[1.1, 1.15], &[1.1]), vec![row(4)], &times);
        assert_eq!(columns(&page, LINE), [179, 237]);
        let ring = columns(&page, RING);
        assert!(ring.iter().all(|x| x.abs_diff(179) <= 4), "{ring:?}");
        assert!(!ring.is_empty());
        // On the join of two rows, a mark is drawn once.
        let mut second = row(2);
        second.room_y = 200;
        let times = [1.0, 1.1, 1.2, 1.3];
        let page = drawn(&sound(&[1.15], &[]), vec![row(2), second], &times);
        assert_eq!(columns(&page, LINE).len(), 1);
    }

    #[test]
    fn the_steps_are_written_only_where_they_differ() {
        assert!(!uneven(&[0.0, 0.1, 0.2, 0.3]));
        // Rounded to whole frames, as `--count` picks them.
        assert!(!uneven(&[0.0, 25.0, 50.0, 74.0, 99.0]));
        assert!(uneven(&[0.0, 0.1, 1.0]));
        // Neither a loop's join nor a single frame is a step.
        assert!(!uneven(&[9.8, 9.9, 0.0, 0.1]));
        assert!(!uneven(&[1.0]) && !uneven(&[]));
    }

    #[test]
    fn amplitude_follows_the_contracts_scale() {
        assert_eq!((amplitude(0.0), amplitude(1.0)), (0.0, 1.0));
        // -6 dB is half.
        assert!((amplitude(0.9) - 0.501).abs() < 0.001);
    }
}
