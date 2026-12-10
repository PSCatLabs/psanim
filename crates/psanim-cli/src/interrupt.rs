//! Ctrl-C while a command writes its outputs (#449). The first Ctrl-C (or
//! SIGTERM, SIGHUP) only raises a flag: the engine polls it as its
//! interrupt, so the render stops with an error, and the error path removes
//! the temporary files, stops ffmpeg and leaves every target as it was
//! ([`crate::atomic`]). A commit made after the flag is up is refused, so a
//! video ffmpeg finished on its own Ctrl-C is not moved into place. A
//! write to ffmpeg, or a wait for it, that ffmpeg holds up (it waits for a
//! FIFO's reader) ends by killing ffmpeg ([`crate::encode`], #539). Then
//! [`exit_if_caught`] ends the process the way the signal would have, so a
//! shell or a script sees an interrupted run. A second Ctrl-C ends the
//! process at once, as it always did. `frame`, `sheet` and `render`
//! install the handler once their program is read: the handler does not
//! end a blocking read, so a program on stdin would otherwise wait for a
//! second Ctrl-C (#510).
//!
//! No crate is added for this: `libc` and `windows-sys` are in `Cargo.lock`
//! already; the handler stores to an atomic and does nothing else.

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, OnceLock};

/// The flag, shared with the engine as its `interrupt`.
static FLAG: OnceLock<Arc<AtomicBool>> = OnceLock::new();
/// The signal that raised it (0 for none; Windows: 1).
static CAUGHT: AtomicI32 = AtomicI32::new(0);

/// The flag the engine's `interrupt` polls.
pub fn flag() -> Arc<AtomicBool> {
    FLAG.get_or_init(|| Arc::new(AtomicBool::new(false)))
        .clone()
}

/// Whether a signal has asked the process to stop.
pub fn caught() -> bool {
    CAUGHT.load(Ordering::SeqCst) != 0
}

fn raise_flag(signal: i32) {
    CAUGHT.store(signal, Ordering::SeqCst);
    if let Some(f) = FLAG.get() {
        f.store(true, Ordering::SeqCst);
    }
}

/// Catch Ctrl-C for the rest of the run. A signal the process was started
/// with ignored (`nohup`, a background job) stays ignored.
pub fn install() {
    flag();
    imp::install();
}

/// After a caught signal, end the process as that signal would have.
pub fn exit_if_caught() {
    let signal = CAUGHT.load(Ordering::SeqCst);
    if signal != 0 {
        imp::exit(signal);
    }
}

#[cfg(unix)]
mod imp {
    extern "C" fn on_signal(signal: libc::c_int) {
        super::raise_flag(signal);
    }

    pub fn install() {
        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            // SAFETY: plain sigaction calls on zeroed structs; the handler
            // only stores to atomics, which is async-signal-safe.
            unsafe {
                let mut old: libc::sigaction = std::mem::zeroed();
                if libc::sigaction(signal, std::ptr::null(), &mut old) != 0
                    || old.sa_sigaction == libc::SIG_IGN
                {
                    continue;
                }
                let mut new: libc::sigaction = std::mem::zeroed();
                new.sa_sigaction = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
                // RESETHAND: a second signal takes the default action.
                new.sa_flags = libc::SA_RESTART | libc::SA_RESETHAND;
                libc::sigemptyset(&mut new.sa_mask);
                libc::sigaction(signal, &new, std::ptr::null_mut());
            }
        }
    }

    pub fn exit(signal: i32) -> ! {
        // SAFETY: restoring the default action and raising the signal.
        unsafe {
            libc::signal(signal, libc::SIG_DFL);
            libc::raise(signal);
        }
        std::process::exit(128 + signal)
    }
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::System::Console::{
        CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler,
    };

    unsafe extern "system" fn on_ctrl(kind: u32) -> windows_sys::core::BOOL {
        if (kind == CTRL_C_EVENT || kind == CTRL_BREAK_EVENT) && !super::caught() {
            super::raise_flag(1);
            return 1;
        }
        // A second Ctrl-C, or a close or logoff: the default handler ends
        // the process.
        0
    }

    pub fn install() {
        // SAFETY: registers a handler that only stores to atomics.
        unsafe {
            SetConsoleCtrlHandler(Some(on_ctrl), 1);
        }
    }

    pub fn exit(_signal: i32) -> ! {
        // STATUS_CONTROL_C_EXIT, what a process Ctrl-C ends exits with.
        std::process::exit(0xC000_013Au32 as i32)
    }
}

#[cfg(not(any(unix, windows)))]
mod imp {
    pub fn install() {}
    pub fn exit(signal: i32) -> ! {
        std::process::exit(128 + signal)
    }
}
