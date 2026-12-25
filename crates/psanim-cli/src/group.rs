//! What a kill reaches: a child and what it started.
//!
//! The MCP server runs each tool as `psanim <command>` in a child, and a
//! render starts ffmpeg (and ffprobe) from that child. A cancel or the time
//! limit has to stop all of them, not psanim alone. The way to say so is
//! the platform's:
//!
//! - Unix: a process group of its own for the child (`prepare`), and the
//!   kill goes to the group.
//! - Windows: a Job Object, set to kill what it holds when its last handle
//!   closes (`attach`), and the kill terminates the job. Closing the
//!   handle is a kill too, so what a call started never outlives the call,
//!   or the server (if it dies, the system closes the handle). A process
//!   the child starts is in the job from birth, and the child itself is
//!   created suspended (`prepare`) and let run only once it is in the job
//!   (`attach`), so it cannot start anything before that. When the system
//!   will not make the job or put the child in it, `attach` kills the
//!   child, still suspended, and the call fails (#585): run without a job,
//!   a cancel or the time limit would stop psanim alone and leave the
//!   ffmpeg it started running.
//!
//! `render` puts its own ffmpeg in a Job Object as well (`prepare_job`,
//! `job_or_none`; Windows only, #495), for an ffmpeg on PATH that is a
//! launcher running the real one. There a refused job is not an error:
//! ffmpeg runs without one, as before.

use std::process::{Child, Command};

/// Before spawning: make the child the leader of a group of its own (Unix),
/// or create it suspended (Windows). `attach` must follow the spawn.
pub fn prepare(cmd: &mut Command) {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(cmd, 0);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(
        cmd,
        windows_sys::Win32::System::Threading::CREATE_SUSPENDED,
    );
    #[cfg(not(any(unix, windows)))]
    let _ = cmd;
}

/// A spawned child and what it starts, to be killed together.
pub struct Group {
    #[cfg(windows)]
    job: windows::Job,
}

/// Right after spawning: put the child in its group (and, on Windows, let
/// it run). When the system refuses (a Job Object cannot be made or
/// joined), the child is killed before it has run and reaped, and the
/// error says why.
pub fn attach(child: &mut Child) -> Result<Group, String> {
    #[cfg(windows)]
    {
        attach_with(child, windows::Job::holding)
    }
    #[cfg(not(windows))]
    {
        let _ = child;
        Ok(Group {})
    }
}

/// `attach`, with the job made by `holding` (a test's stand-in fails).
#[cfg(windows)]
fn attach_with(
    child: &mut Child,
    holding: impl FnOnce(&Child) -> std::io::Result<windows::Job>,
) -> Result<Group, String> {
    match holding(child) {
        Ok(job) => {
            windows::resume(child);
            Ok(Group { job })
        }
        Err(e) => {
            // Still suspended: it has started nothing.
            let _ = child.kill();
            let _ = child.wait();
            Err(format!(
                "cannot put psanim in a Job Object ({e}), so a cancel or the time limit could not stop the ffmpeg a render starts; the call was not run"
            ))
        }
    }
}

/// A Job Object for a child that runs whether or not the system makes one
/// (Windows): `render` puts its ffmpeg in one, so that killing an ffmpeg
/// that is a launcher reaches the real ffmpeg it started (#495). The child
/// was spawned after [`prepare_job`]. Unlike [`attach`], a refusal does
/// not fail the call: the child runs without a job, as it did before, and
/// a kill reaches it alone.
#[cfg(windows)]
pub fn job_or_none(child: &Child) -> Option<windows::Job> {
    job_or_none_with(child, windows::Job::holding)
}

/// `job_or_none`, with the job made by `holding` (a test's stand-in fails).
#[cfg(windows)]
fn job_or_none_with(
    child: &Child,
    holding: impl FnOnce(&Child) -> std::io::Result<windows::Job>,
) -> Option<windows::Job> {
    let job = holding(child).ok();
    // Let it run in either case: never left suspended.
    windows::resume(child);
    job
}

/// Before spawning a child for [`job_or_none`]: create it suspended, so it
/// starts nothing before it is in the job. Its process group is left as
/// it is.
#[cfg(windows)]
pub fn prepare_job(cmd: &mut Command) {
    std::os::windows::process::CommandExt::creation_flags(
        cmd,
        windows_sys::Win32::System::Threading::CREATE_SUSPENDED,
    );
}

impl Group {
    /// Kill the child and what it started, then reap the child.
    pub fn kill(&self, child: &mut Child) {
        // The system call, not the `kill` program, which a server's PATH
        // may not have (#734). The group's id is the child's pid
        // (`prepare`), still the child's own: it is reaped only below.
        #[cfg(unix)]
        if let Ok(group @ 2..) = libc::pid_t::try_from(child.id()) {
            // SAFETY: a plain system call on a process group's id.
            unsafe {
                libc::killpg(group, libc::SIGKILL);
            }
        }
        #[cfg(windows)]
        self.job.terminate();
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(windows)]
pub mod windows {
    use std::io;
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject,
    };

    // ntdll is always loaded; windows-sys has no binding for this one.
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtResumeProcess(process: HANDLE) -> i32;
    }

    /// Let a child created suspended (`prepare`) run.
    pub fn resume(child: &Child) {
        // SAFETY: the process handle is the child's own, open for as long
        // as `child` is.
        unsafe {
            NtResumeProcess(child.as_raw_handle() as HANDLE);
        }
    }

    /// A Job Object that kills every process in it when it is closed.
    pub struct Job(HANDLE);

    // A handle is a number the system looks up; any thread may use it.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    impl Job {
        /// A job holding `child`, or the system's error if one cannot be
        /// made or joined.
        pub fn holding(child: &Child) -> io::Result<Job> {
            // SAFETY: plain system calls. The handle made here is owned by
            // the returned `Job` (closed on drop, or at once on failure),
            // the information struct is zeroed (a valid value for it) and
            // sized as the call expects, and the process handle is the
            // child's own, open for as long as `child` is.
            unsafe {
                let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if handle.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let job = Job(handle);
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let set = SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    (&raw const info).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                // The error is read before `job` is dropped: closing the
                // handle could overwrite it.
                if set == 0 {
                    let e = io::Error::last_os_error();
                    return Err(e);
                }
                if AssignProcessToJobObject(job.0, child.as_raw_handle() as HANDLE) == 0 {
                    let e = io::Error::last_os_error();
                    return Err(e);
                }
                Ok(job)
            }
        }

        /// Terminate every process in the job.
        pub fn terminate(&self) {
            // SAFETY: the handle is open for as long as `self` is.
            unsafe {
                TerminateJobObject(self.0, 1);
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: the handle is ours and closed only here. Closing the
            // last handle kills what the job still holds.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

#[cfg(all(test, windows))]
pub(crate) mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    /// `cmd /c ping`, which keeps running for two minutes: cmd.exe is the
    /// child, ping.exe the process it starts, which a plain kill of cmd.exe
    /// leaves running. Created suspended, as `prepare` has it; `attach`
    /// lets it run.
    fn spawn_cmd_with_ping() -> Child {
        let mut cmd = Command::new("cmd.exe");
        prepare(&mut cmd);
        cmd.raw_arg("/d /c ping -n 120 127.0.0.1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd.spawn().unwrap()
    }

    /// PowerShell's answer to one expression, trimmed.
    pub(crate) fn powershell(expr: &str) -> String {
        let out = Command::new("powershell.exe")
            .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", expr])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// The process id of the ping `parent` started, once it has.
    pub(crate) fn ping_of(parent: u32) -> String {
        let started = Instant::now();
        loop {
            let id = powershell(&format!(
                "(Get-CimInstance Win32_Process -Filter \"ParentProcessId={parent} and Name='PING.EXE'\" | Select-Object -First 1).ProcessId"
            ));
            if !id.is_empty() {
                return id;
            }
            assert!(
                started.elapsed() < Duration::from_secs(30),
                "cmd.exe {parent} started no ping.exe"
            );
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    pub(crate) fn running(pid: &str) -> bool {
        powershell(&format!(
            "if (Get-Process -Id {pid} -ErrorAction SilentlyContinue) {{ 'yes' }} else {{ 'no' }}"
        )) == "yes"
    }

    /// Without a job a kill leaves what the child started (the control that
    /// shows the test can fail); with one, the kill reaches it.
    #[test]
    fn a_kill_reaches_what_the_child_started() {
        let mut plain = spawn_cmd_with_ping();
        windows::resume(&plain);
        let stray = ping_of(plain.id());
        let _ = plain.kill();
        let _ = plain.wait();
        std::thread::sleep(Duration::from_millis(500));
        let left = running(&stray);
        let _ = Command::new("taskkill")
            .args(["/F", "/PID", &stray])
            .output();
        assert!(
            left,
            "without a job, ping.exe {stray} should outlive cmd.exe"
        );

        let mut child = spawn_cmd_with_ping();
        let group = attach(&mut child).expect("a job object for the child");
        let ping = ping_of(child.id());
        group.kill(&mut child);
        let started = Instant::now();
        while running(&ping) {
            assert!(
                started.elapsed() < Duration::from_secs(15),
                "ping.exe {ping} outlived the job's kill"
            );
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// Dropping the group (the call is over, or the server is gone) kills
    /// what is left.
    #[test]
    fn dropping_the_group_kills_what_is_left() {
        let mut child = spawn_cmd_with_ping();
        let group = attach(&mut child).expect("a job object for the child");
        let ping = ping_of(child.id());
        drop(group);
        let started = Instant::now();
        while running(&ping) {
            assert!(
                started.elapsed() < Duration::from_secs(15),
                "ping.exe {ping} outlived the closed job"
            );
            std::thread::sleep(Duration::from_millis(200));
        }
        let _ = child.wait();
    }

    /// A child the system will not put in a job is killed before it runs
    /// (#585): it has exited, it never started its ping, and the error
    /// says why.
    #[test]
    fn a_child_with_no_job_never_runs() {
        let mut child = spawn_cmd_with_ping();
        let pid = child.id();
        let refused = attach_with(&mut child, |_| {
            Err(std::io::Error::other("refused by the test"))
        });
        let Err(why) = refused else {
            panic!("attach ran the child without a job");
        };
        assert!(why.contains("refused by the test"), "{why}");
        assert!(
            child.try_wait().unwrap().is_some(),
            "cmd.exe {pid} is still running"
        );
        // A count, so a query that failed (and printed nothing) is not
        // read as "no ping".
        let pings = powershell(&format!(
            "@(Get-CimInstance Win32_Process -Filter \"ParentProcessId={pid} and Name='PING.EXE'\" -ErrorAction Stop).Count"
        ));
        assert_eq!(pings, "0", "cmd.exe {pid}: ping.exe processes");
    }

    /// A job the system will not make leaves the child running, not
    /// suspended (`render`'s ffmpeg, #495): it starts its ping.
    #[test]
    fn a_child_with_no_job_runs_without_one() {
        let mut cmd = Command::new("cmd.exe");
        prepare_job(&mut cmd);
        cmd.raw_arg("/d /c ping -n 120 127.0.0.1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = cmd.spawn().unwrap();
        let job = job_or_none_with(&child, |_| {
            Err(std::io::Error::other("refused by the test"))
        });
        assert!(job.is_none());
        let ping = ping_of(child.id());
        let _ = child.kill();
        let _ = child.wait();
        let _ = Command::new("taskkill")
            .args(["/F", "/PID", &ping])
            .output();
    }
}
