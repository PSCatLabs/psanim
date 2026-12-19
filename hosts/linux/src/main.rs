#[cfg(target_os = "linux")]
mod linux {
    use std::path::PathBuf;
    use std::time::Instant;

    use minifb::{ScaleMode, Window, WindowOptions};
    use psanim::{Movie, Options, Param, Scale, catalog};

    const WIDTH: usize = 480;
    const HEIGHT: usize = 160;
    const MATTE: [u8; 3] = [11, 13, 18];

    enum Mode {
        Help,
        Window,
        Once { path: PathBuf, clock: Option<f64> },
    }

    fn parse_args() -> Result<Mode, String> {
        let mut args = std::env::args().skip(1);
        let Some(first) = args.next() else {
            return Ok(Mode::Window);
        };
        if first == "--help" || first == "-h" {
            println!("Usage: psanim-linux-widget [--once OUTPUT.png [--clock SECONDS]]");
            println!("With no options, opens a live native clock window (X11 or XWayland).");
            return Ok(Mode::Help);
        }
        if first != "--once" {
            return Err(format!("unknown option: {first}"));
        }
        let path = args.next().ok_or("--once needs an output path")?;
        let mut clock = None;
        if let Some(flag) = args.next() {
            if flag != "--clock" {
                return Err(format!("unknown option: {flag}"));
            }
            let value = args.next().ok_or("--clock needs seconds since midnight")?;
            let seconds = value
                .parse::<f64>()
                .map_err(|_| "--clock needs a number".to_string())?;
            if !seconds.is_finite() || !(0.0..86400.0).contains(&seconds) {
                return Err("--clock must be in [0, 86400)".to_string());
            }
            clock = Some(seconds);
        }
        if args.next().is_some() {
            return Err("too many arguments".to_string());
        }
        Ok(Mode::Once {
            path: path.into(),
            clock,
        })
    }

    fn open_clock() -> Result<Movie, String> {
        let source = catalog::source("clock-digital").ok_or("catalog clock is missing")?;
        let mut options = Options {
            scale: Scale::Width(WIDTH as u32),
            read_roots: Some(Vec::new()),
            ..Options::default()
        };
        options
            .params
            .insert("Signal".to_owned(), Param::Text("clock".to_owned()));
        Movie::load(source, &options).map_err(|e| e.to_string())
    }

    /// Seconds since local midnight, with the fraction of the second: the
    /// clock's colons blink on the half second.
    fn local_seconds() -> Result<f64, String> {
        let since_epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "the system clock is before 1970".to_string())?;
        let now = libc::time_t::try_from(since_epoch.as_secs())
            .map_err(|_| "the system clock is out of range".to_string())?;
        let mut local = std::mem::MaybeUninit::<libc::tm>::uninit();
        if unsafe { libc::localtime_r(&now, local.as_mut_ptr()) }.is_null() {
            return Err("could not convert the system clock to local time".to_string());
        }
        let local = unsafe { local.assume_init() };
        Ok(
            f64::from(local.tm_hour * 3600 + local.tm_min * 60 + local.tm_sec)
                + f64::from(since_epoch.subsec_nanos()) / 1e9,
        )
    }

    fn opaque_rgb(rgba: &[u8], output: &mut [u32]) {
        let (channels, remainder) = rgba.as_chunks::<4>();
        assert!(remainder.is_empty() && channels.len() == output.len());
        for (pixel, channels) in output.iter_mut().zip(channels) {
            let alpha = u32::from(channels[3]);
            let over = |foreground: u8, background: u8| {
                u32::from(foreground) + (u32::from(background) * (255 - alpha) + 127) / 255
            };
            *pixel = (over(channels[0], MATTE[0]) << 16)
                | (over(channels[1], MATTE[1]) << 8)
                | over(channels[2], MATTE[2]);
        }
    }

    fn run_once(path: PathBuf, clock: f64) -> Result<(), String> {
        let mut movie = open_clock()?;
        movie.set_signal("clock", clock);
        let frame = movie.render_at(0.0).map_err(|e| e.to_string())?;
        std::fs::write(&path, frame.to_png()).map_err(|e| e.to_string())?;
        println!("wrote {}", path.display());
        Ok(())
    }

    fn run_window() -> Result<(), String> {
        let mut movie = open_clock()?;
        let mut window = Window::new(
            "psanim clock",
            WIDTH,
            HEIGHT,
            WindowOptions {
                resize: true,
                scale_mode: ScaleMode::AspectRatioStretch,
                ..WindowOptions::default()
            },
        )
        .map_err(|e| e.to_string())?;
        window.set_background_color(MATTE[0], MATTE[1], MATTE[2]);
        window.set_target_fps(10);
        let mut pixels = vec![0; WIDTH * HEIGHT];
        let started = Instant::now();
        while window.is_open() {
            let time = started.elapsed().as_secs_f64();
            movie.set_signal("clock", local_seconds()?);
            if !movie.unchanged_at(time) {
                let frame = movie.render_at(time).map_err(|e| e.to_string())?;
                opaque_rgb(frame.premultiplied, &mut pixels);
            }
            window
                .update_with_buffer(&pixels, WIDTH, HEIGHT)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn run() -> Result<(), String> {
        match parse_args()? {
            Mode::Help => Ok(()),
            Mode::Window => run_window(),
            Mode::Once { path, clock } => run_once(
                path,
                match clock {
                    Some(seconds) => seconds,
                    None => local_seconds()?,
                },
            ),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn clock_renders_a_native_frame_without_a_window() {
            let mut movie = open_clock().unwrap();
            movie.set_signal("clock", 12.0 * 3600.0 + 34.0 * 60.0 + 56.0);
            let frame = movie.render_at(0.0).unwrap();
            assert_eq!((frame.width, frame.height), (480, 160));
            assert_eq!(&frame.to_png()[..8], b"\x89PNG\r\n\x1a\n");
        }

        #[test]
        fn transparent_pixels_are_composited_on_the_window_matte() {
            let mut output = [0; 2];
            opaque_rgb(&[0, 0, 0, 0, 100, 50, 25, 255], &mut output);
            assert_eq!(output, [0x0b0d12, 0x643219]);
        }
    }
}

#[cfg(target_os = "linux")]
fn main() {
    if let Err(error) = linux::run() {
        eprintln!("psanim-linux-widget: {error}");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("psanim-linux-widget requires Linux");
    std::process::exit(1);
}
