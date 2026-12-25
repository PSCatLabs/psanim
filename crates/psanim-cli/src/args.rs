//! Command-line parsing: small, dependency-free, and strict. An unknown
//! flag is an error that names the flag, not something silently ignored.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use psanim::{Budget, Limits, MotionBlur, Options, Param, Scale, Signals};

/// Flags shared by every command that loads a movie.
#[derive(Default)]
pub struct Common {
    pub file: Option<PathBuf>,
    pub scale: Option<Scale>,
    pub fps: Option<f64>,
    pub duration: Option<f64>,
    pub seed: Option<i64>,
    pub params: BTreeMap<String, Param>,
    pub signal_files: Vec<PathBuf>,
    /// `--text NAME=VALUE`, in the order given: text signals for
    /// `textsignal`, set after the `--signals` files.
    pub texts: Vec<(String, String)>,
    pub untrusted: bool,
    pub max_steps: Option<u64>,
    pub max_seconds: Option<f64>,
    pub max_memory_mb: Option<usize>,
    pub read_roots: Vec<PathBuf>,
    pub motion_blur: Option<u32>,
    pub shutter: Option<f64>,
    pub json: bool,
    pub quiet: bool,
    pub output: Option<PathBuf>,
    pub threads: usize,
    /// Flags a specific command understands, collected for it to read.
    pub extra: BTreeMap<String, String>,
}

/// Flags that take no value.
const SWITCHES: &[&str] = &[
    "libs",
    "json",
    "quiet",
    "untrusted",
    "markdown",
    "no-blur",
    "keep-frames",
    "all",
    "sheet",
    "no-sounds",
    "open",
];

impl Common {
    /// Parse `args` (after the command name). `known` lists the
    /// command-specific flags that are allowed.
    pub fn parse(args: &[String], known: &[&str]) -> Result<Common, String> {
        let mut c = Common::default();
        let mut it = args.iter().peekable();
        while let Some(arg) = it.next() {
            let Some(flag) = arg
                .strip_prefix("--")
                .or_else(|| arg.strip_prefix('-').filter(|f| f.len() == 1))
            else {
                if c.file.is_some() {
                    return Err(format!(
                        "unexpected argument '{arg}' (one program file per command)"
                    ));
                }
                c.file = Some(PathBuf::from(arg));
                continue;
            };
            let (flag, inline) = match flag.split_once('=') {
                Some((f, v)) => (f, Some(v.to_string())),
                None => (flag, None),
            };
            let flag = match flag {
                "o" => "output",
                "j" => "threads",
                "q" => "quiet",
                f => f,
            };
            let value =
                |it: &mut std::iter::Peekable<std::slice::Iter<String>>| -> Result<String, String> {
                    match inline.clone().or_else(|| it.next().cloned()) {
                        Some(v) => Ok(v),
                        None => Err(format!("--{flag} needs a value")),
                    }
                };
            fn num<T: std::str::FromStr>(flag: &str, v: &str) -> Result<T, String> {
                v.parse()
                    .map_err(|_| format!("--{flag}: '{v}' is not a valid number"))
            }
            match flag {
                "json" => c.json = true,
                "quiet" => c.quiet = true,
                "untrusted" => c.untrusted = true,
                "output" => c.output = Some(PathBuf::from(value(&mut it)?)),
                "scale" => c.scale = Some(Scale::Factor(num(flag, &value(&mut it)?)?)),
                "width" => c.scale = Some(Scale::Width(num(flag, &value(&mut it)?)?)),
                "height" => c.scale = Some(Scale::Height(num(flag, &value(&mut it)?)?)),
                "fps" => c.fps = Some(num(flag, &value(&mut it)?)?),
                "duration" => c.duration = Some(num(flag, &value(&mut it)?)?),
                "seed" => c.seed = Some(num(flag, &value(&mut it)?)?),
                "threads" => c.threads = num(flag, &value(&mut it)?)?,
                "max-steps" => c.max_steps = Some(num::<f64>(flag, &value(&mut it)?)? as u64),
                "max-seconds" => {
                    let v = value(&mut it)?;
                    let s: f64 = num(flag, &v)?;
                    // Negative, NaN, infinite or too large is not a duration.
                    std::time::Duration::try_from_secs_f64(s).map_err(|_| {
                        format!("--{flag}: '{v}' is not a number of seconds (0 or more)")
                    })?;
                    c.max_seconds = Some(s);
                }
                "max-memory-mb" => c.max_memory_mb = Some(num(flag, &value(&mut it)?)?),
                "motion-blur" => c.motion_blur = Some(num(flag, &value(&mut it)?)?),
                "shutter" => c.shutter = Some(num(flag, &value(&mut it)?)?),
                "read-root" => c.read_roots.push(PathBuf::from(value(&mut it)?)),
                "signals" => c.signal_files.push(PathBuf::from(value(&mut it)?)),
                "text" => {
                    let v = value(&mut it)?;
                    let (k, v) = v
                        .split_once('=')
                        .filter(|(k, _)| !k.is_empty())
                        .ok_or_else(|| format!("--text wants name=value, got '{v}'"))?;
                    c.texts.push((k.to_string(), v.to_string()));
                }
                "param" => {
                    let v = value(&mut it)?;
                    let (k, v) = v
                        .split_once('=')
                        .ok_or_else(|| format!("--param wants name=value, got '{v}'"))?;
                    let p = Param::from_command_line(v).map_err(|e| format!("--param {k}: {e}"))?;
                    c.params.insert(k.to_string(), p);
                }
                f if known.contains(&f) => {
                    let v = if SWITCHES.contains(&f) {
                        "true".to_string()
                    } else {
                        value(&mut it)?
                    };
                    c.extra.insert(f.to_string(), v);
                }
                f => {
                    return Err(format!("unknown option --{f} (see `psanim help`)"));
                }
            }
        }
        Ok(c)
    }

    pub fn extra_num<T: std::str::FromStr>(&self, key: &str) -> Result<Option<T>, String> {
        match self.extra.get(key) {
            None => Ok(None),
            Some(v) => v
                .parse()
                .map(Some)
                .map_err(|_| format!("--{key}: '{v}' is not a valid number")),
        }
    }

    pub fn has(&self, key: &str) -> bool {
        self.extra.contains_key(key)
    }

    /// The program file and its text.
    pub fn source(&self) -> Result<(PathBuf, String), String> {
        let path = self.file.clone().ok_or("no program file given")?;
        // `-`: the program on stdin. It has no directory of its own, so
        // relative names in it start at the working directory.
        let bytes = if path == Path::new("-") {
            let mut b = Vec::new();
            std::io::Read::read_to_end(&mut std::io::stdin().lock(), &mut b)
                .map_err(|e| format!("cannot read the program from stdin: {e}"))?;
            b
        } else {
            std::fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?
        };
        Ok((path, program_text(bytes)))
    }

    /// The folders the program may read from: its own, and nothing else,
    /// unless told otherwise. An untrusted one reads only the built-in
    /// libraries.
    pub fn may_read(&self) -> Option<Vec<PathBuf>> {
        if !self.read_roots.is_empty() {
            Some(self.read_roots.clone())
        } else if self.untrusted {
            Some(Vec::new())
        } else {
            self.file.as_ref().and_then(|f| f.parent()).map(|d| {
                vec![if d.as_os_str().is_empty() {
                    PathBuf::from(".")
                } else {
                    d.to_path_buf()
                }]
            })
        }
    }

    /// The heap growth `--max-memory-mb` allows, in bytes, or `--untrusted`
    /// by itself (1 GiB).
    pub fn max_memory(&self) -> Option<usize> {
        self.max_memory_mb
            .map(|mb| mb.saturating_mul(1 << 20))
            .or(self.untrusted.then_some(1 << 30))
    }

    /// The engine options these flags ask for. `default_scale` applies when
    /// no size flag was given.
    pub fn options(&self, default_scale: Scale) -> Result<Options, String> {
        let mut signals = Signals::default();
        for f in &self.signal_files {
            let text = std::fs::read_to_string(f)
                .map_err(|e| format!("cannot read {}: {e}", f.display()))?;
            signals.extend(Signals::from_csv(&text).map_err(|e| format!("{}: {e}", f.display()))?);
        }
        for (name, text) in &self.texts {
            signals.set_text(name, Some(text));
        }
        let mut budget = if self.untrusted {
            Budget::untrusted()
        } else {
            Budget::trusted()
        };
        let cap = |mut l: Limits| {
            if let Some(s) = self.max_steps {
                l = l.with_max_steps(s);
            }
            if let Some(s) = self.max_seconds {
                l = l.with_max_time(std::time::Duration::from_secs_f64(s));
            }
            if let Some(bytes) = self.max_memory() {
                l = l.with_max_memory(bytes);
            }
            l
        };
        budget.setup = cap(budget.setup);
        budget.frame = cap(budget.frame);
        let motion_blur = if self.has("no-blur") {
            Some(None)
        } else {
            match (self.motion_blur, self.shutter) {
                (Some(0), _) => Some(None),
                (Some(samples), shutter) => Some(Some(MotionBlur {
                    samples,
                    shutter: shutter.unwrap_or(0.5),
                })),
                (None, _) => None,
            }
        };
        Ok(Options {
            scale: self.scale.unwrap_or(default_scale),
            fps: self.fps,
            duration: self.duration,
            seed: self.seed,
            params: self.params.clone(),
            signals,
            budget,
            motion_blur,
            read_roots: self.may_read(),
            base_dir: self
                .file
                .as_ref()
                .and_then(|f| f.parent())
                .filter(|d| !d.as_os_str().is_empty())
                .map(Path::to_path_buf),
            // Raised by Ctrl-C while a command that writes runs.
            interrupt: Some(crate::interrupt::flag()),
            clock: Some(clock),
        })
    }
}

/// A program's bytes as text. PostScript is bytes; a movie program is text.
/// Latin-1 bytes in strings survive as the characters they are.
pub fn program_text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap_or_else(|e| e.into_bytes().iter().map(|b| *b as char).collect())
}

/// Seconds since the first call: the clock the engine times a program's
/// code before `animation` with.
fn clock() -> f64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_secs_f64()
}

/// Parse a list like `0,1.5,3` or a single number.
pub fn number_list(text: &str, what: &str) -> Result<Vec<f64>, String> {
    text.split(',')
        .map(|p| {
            p.trim()
                .parse::<f64>()
                .map_err(|_| format!("{what}: '{p}' is not a number"))
        })
        .collect()
}
