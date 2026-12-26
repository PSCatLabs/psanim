//! A soundtrack's credit (#195): its title, artist, licence and source.
//! It comes from the `--audio-title`, `--audio-artist`, `--audio-licence`
//! and `--audio-source` flags, each over the file's own tag, and goes
//! into the film's container as metadata; `info --audio` prints it.

use std::path::Path;

use serde_json::{Value, json};

use crate::encode::{Answer, Format, QUIET, tool};

/// What a soundtrack is and whose it is. Every field may be missing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Credit {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub licence: Option<String>,
    pub source: Option<String>,
}

/// The flags that give a credit's fields, in [`Credit::fields`] order.
pub const FLAGS: [&str; 4] = [
    "audio-title",
    "audio-artist",
    "audio-licence",
    "audio-source",
];

/// The tags a file's credit is read from, for each field in
/// [`Credit::fields`] order, the first found winning.
const TAGS: [&[&str]; 4] = [
    &["title"],
    &["artist", "album_artist", "author"],
    &["license", "licence"],
    &["source", "url", "purl", "www"],
];

/// The container keys a film's credit is written under, in
/// [`Credit::fields`] order.
pub const KEYS: [&str; 4] = [
    "soundtrack_title",
    "soundtrack_artist",
    "soundtrack_licence",
    "soundtrack_source",
];

impl Credit {
    fn fields(&self) -> [&Option<String>; 4] {
        [&self.title, &self.artist, &self.licence, &self.source]
    }

    fn fields_mut(&mut self) -> [&mut Option<String>; 4] {
        [
            &mut self.title,
            &mut self.artist,
            &mut self.licence,
            &mut self.source,
        ]
    }

    pub fn is_empty(&self) -> bool {
        self.fields().iter().all(|f| f.is_none())
    }

    /// The credit a file's own tags give, read with `ffprobe`: the
    /// container's tags, then its first audio stream's (an Ogg file keeps
    /// them on the stream). Empty when ffprobe cannot run or finds none.
    pub fn from_tags(path: &Path) -> Credit {
        let Ok(out) = tool("ffprobe")
            .args(["-v", "error", "-select_streams", "a:0"])
            .args(["-show_entries", "format_tags:stream_tags", "-of", "json"])
            .arg(path)
            .answer(QUIET, &crate::interrupt::caught)
        else {
            return Credit::default();
        };
        let v: Value = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
        let mut tags: Vec<(String, String)> = Vec::new();
        let mut take = |t: &Value| {
            if let Some(m) = t.as_object() {
                for (k, v) in m {
                    if let Some(s) = v.as_str() {
                        tags.push((k.to_ascii_lowercase(), s.to_string()));
                    }
                }
            }
        };
        take(&v["format"]["tags"]);
        if let Some(streams) = v["streams"].as_array() {
            streams.iter().for_each(|s| take(&s["tags"]));
        }
        let mut c = Credit::default();
        for (field, names) in c.fields_mut().into_iter().zip(TAGS) {
            *field = names.iter().find_map(|n| {
                tags.iter()
                    .find(|(k, v)| k == n && !v.trim().is_empty())
                    .map(|(_, v)| v.trim().to_string())
            });
        }
        c
    }

    /// `self` (the flags) over `under` (the file's tags), field by field.
    pub fn over(mut self, under: Credit) -> Credit {
        let under = under.fields().map(Clone::clone);
        for (f, u) in self.fields_mut().into_iter().zip(under) {
            if f.is_none() {
                *f = u;
            }
        }
        self
    }

    /// The credit's fields as JSON, a missing one `null`.
    pub fn json(&self) -> Value {
        json!({"title": self.title, "artist": self.artist,
               "licence": self.licence, "source": self.source})
    }

    /// One line for a person: `"Fresh" by psanim, CC0 1.0, from URL`.
    pub fn line(&self) -> String {
        let mut parts = Vec::new();
        let mut head = String::new();
        if let Some(t) = &self.title {
            head = format!("\u{201c}{t}\u{201d}");
        }
        if let Some(a) = &self.artist {
            if !head.is_empty() {
                head.push(' ');
            }
            head += &format!("by {a}");
        }
        if !head.is_empty() {
            parts.push(head);
        }
        if let Some(l) = &self.licence {
            parts.push(format!("licence {l}"));
        }
        if let Some(s) = &self.source {
            parts.push(format!("source {s}"));
        }
        parts.join(", ")
    }

    /// ffmpeg's `-metadata` arguments for the credit in a film of
    /// `format`: each field under its key ([`KEYS`]), and a `comment`
    /// that says the whole credit, which players show. An MP4 or a
    /// QuickTime file keeps keys of its own only with the `movflags`
    /// [`Credit::movflags`] gives.
    pub fn metadata_args(&self, format: Format) -> Vec<String> {
        if self.is_empty() || format.audio_codec().is_none() {
            return Vec::new();
        }
        let mut args = Vec::new();
        for (key, v) in KEYS.iter().zip(self.fields()) {
            if let Some(v) = v {
                args.extend(["-metadata".to_string(), format!("{key}={v}")]);
            }
        }
        args.extend([
            "-metadata".to_string(),
            format!("comment=Soundtrack: {}", self.line()),
        ]);
        args
    }

    /// Whether an MP4 or a QuickTime film needs `+use_metadata_tags` for
    /// the credit's own keys: without it the muxer drops them.
    pub fn needs_metadata_tags(&self, format: Format) -> bool {
        !self.is_empty() && matches!(format.muxer(), "mp4" | "mov")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn credit(t: &str, a: &str, l: &str, s: &str) -> Credit {
        let f = |v: &str| (!v.is_empty()).then(|| v.to_string());
        Credit {
            title: f(t),
            artist: f(a),
            licence: f(l),
            source: f(s),
        }
    }

    #[test]
    fn flags_win_field_by_field() {
        let flags = credit("Mine", "", "CC0 1.0", "");
        let tags = credit("Theirs", "Someone", "CC BY 4.0", "https://x");
        assert_eq!(
            flags.over(tags),
            credit("Mine", "Someone", "CC0 1.0", "https://x")
        );
    }

    #[test]
    fn the_line_says_what_is_there() {
        assert_eq!(
            credit("Fresh", "psanim", "CC0 1.0", "beat.py").line(),
            "\u{201c}Fresh\u{201d} by psanim, licence CC0 1.0, source beat.py"
        );
        assert_eq!(credit("", "", "CC0 1.0", "").line(), "licence CC0 1.0");
        assert_eq!(credit("", "A", "", "").line(), "by A");
    }

    #[test]
    fn metadata_only_for_a_format_with_sound() {
        let c = credit("Fresh", "", "CC0 1.0", "");
        assert!(c.metadata_args(Format::Gif).is_empty());
        assert!(Credit::default().metadata_args(Format::Mp4).is_empty());
        assert_eq!(
            c.metadata_args(Format::WebM),
            [
                "-metadata",
                "soundtrack_title=Fresh",
                "-metadata",
                "soundtrack_licence=CC0 1.0",
                "-metadata",
                "comment=Soundtrack: \u{201c}Fresh\u{201d}, licence CC0 1.0",
            ]
        );
        assert!(c.needs_metadata_tags(Format::Mp4));
        assert!(c.needs_metadata_tags(Format::ProRes));
        assert!(!c.needs_metadata_tags(Format::WebM));
        assert!(!Credit::default().needs_metadata_tags(Format::Mp4));
    }
}
