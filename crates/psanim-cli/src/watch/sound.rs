//! The sound `psanim watch` plays: the one `render` would put in the film,
//! the soundtrack at its offset and level with the declaration's `/Cues`
//! mixed over it, as one WAV file as long as the film. So the page has one
//! thing to play, whatever the soundtrack's format, and a picture that
//! follows it is in step with the render's.
//!
//! What a simulation's step sounds is not in it: the page plays that as
//! the frames go by ([`super::steps`]).

use std::path::PathBuf;

use psanim::Meta;
use psanim::sound::Cue;

use super::files::{Sig, sign};
use crate::args::Common;
use crate::encode::Soundtrack;
use crate::{Fail, credit, mix};

/// The longest film whose sound is made, in seconds: it is held in memory,
/// 0.2 MB a second and twice as much again while it is mixed. A movie
/// meant to run for ever may declare a day.
const LONGEST: f64 = 20.0 * 60.0;

/// What a sound was made from: the same again needs no new one.
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    /// The film's length.
    pub seconds: f64,
    cues: Vec<Cue>,
    inputs: Vec<Sig>,
}

/// The files the sound is made from: the soundtrack, the `--sounds` map
/// and the files it names, whether they are there or not.
pub fn inputs(c: &Common) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = c
        .extra
        .get("audio")
        .map(PathBuf::from)
        .into_iter()
        .collect();
    if let Some(map) = c.extra.get("sounds") {
        files.push(map.into());
        if let Ok(m) = mix::SoundMap::read_names(map.as_ref()) {
            files.extend(m.entries.into_values().map(|e| e.file));
        }
    }
    files
}

pub fn key(c: &Common, meta: &Meta) -> Key {
    Key {
        seconds: meta.frames as f64 / meta.fps,
        cues: if c.has("no-sounds") {
            Vec::new()
        } else {
            meta.cues.clone()
        },
        inputs: sign(&inputs(c)),
    }
}

impl Key {
    /// Whether the film has any sound at all.
    pub fn is_silent(&self, c: &Common) -> bool {
        self.cues.is_empty() && !c.has("audio")
    }
}

pub fn words(f: Fail) -> String {
    match f {
        Fail::Usage(m) | Fail::Output(m) => m,
        Fail::Program(e) => e.message,
    }
}

/// The film's sound as a WAV file.
pub fn make(
    c: &Common,
    meta: &Meta,
    key: &Key,
    stopped: &dyn Fn() -> bool,
) -> Result<Vec<u8>, String> {
    if key.seconds > LONGEST {
        return Err(format!(
            "the film is {:.0} s long, and the preview plays the sound of one up to {LONGEST} s; --duration makes it shorter",
            key.seconds
        ));
    }
    let mut sounds = mix::Mix::default();
    sounds.map = crate::sound_map(c).map_err(words)?;
    sounds.add_cues(&key.cues, 0.0, key.seconds.min(meta.duration))?;
    sounds.load_files(stopped)?;
    let bed = match c.extra.get("audio").map(PathBuf::from) {
        Some(path) => {
            let source_seconds = Soundtrack::probe(&path).map_err(|e| match e {
                Ok(m) | Err(m) => m,
            })?;
            let track = Soundtrack {
                credit: credit::Credit::default(),
                offset: c.extra_num("audio-offset")?.unwrap_or(0.0),
                start: 0.0,
                seconds: key.seconds,
                source_seconds,
                gain_db: crate::audio_gain(c).map_err(words)?.unwrap_or(0.0),
                path,
            };
            Some(track.decode(mix::RATE, stopped)?)
        }
        None => None,
    };
    let track = sounds.render(key.seconds, bed, stopped)?;
    Ok(wav16(&track, 2, mix::RATE))
}

/// A WAV file of 16-bit samples, which every browser plays.
pub fn wav16(samples: &[f32], channels: u16, rate: u32) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + samples.len() * 2);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&channels.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 2 * u32::from(channels)).to_le_bytes());
    b.extend_from_slice(&(2 * channels).to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        b.extend_from_slice(&v.to_le_bytes());
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_16_bit_wav_reads_back() {
        let w = wav16(&[0.5, -0.5, 2.0, -2.0], 2, 48_000);
        let s = crate::analyze::read_wav(&mut std::io::Cursor::new(&w), w.len() as u64)
            .unwrap()
            .unwrap();
        assert_eq!((s.rate, s.channels, s.samples()), (48_000, 2, 2));
        assert_eq!(w.len(), 44 + 8);
        assert_eq!(
            &w[48..52],
            &[0xff, 0x7f, 0x01, 0x80],
            "clipped, not wrapped"
        );
    }
}
