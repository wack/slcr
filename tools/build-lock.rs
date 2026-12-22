//! Runs a command holding an exclusive lock on a file, for
//! `prebuilt-test.sh`, which compiles it with `rustc` alone (never cargo).
//!
//! `build-lock LOCK-FILE PROGRAM [ARGS...]` creates LOCK-FILE if it must
//! and tries to lock it, without waiting. If another process holds the
//! lock, it exits with `HELD`, and the caller waits and tries again. Any
//! other failure is an error, `FAILED`, never a wait. Holding the lock, it
//! runs PROGRAM and exits with its status, or with 128 plus the signal
//! that killed it.
//!
//! The lock is std's `File::try_lock`, which on macOS and Linux is
//! flock(2): it belongs to the open file description, and the kernel
//! releases it once every descriptor of it is closed. PROGRAM gets one as
//! its standard input, which everything it starts inherits, so the lock
//! lasts as long as the slowest of them, even if this process is killed
//! first, and no process killed outright, as `slcr check` kills
//! validators, can leave it held.

use std::ffi::OsString;
use std::fs::{OpenOptions, TryLockError};
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, ExitCode, Stdio};

/// Another process holds the lock (`EX_TEMPFAIL`).
const HELD: u8 = 75;
/// Anything else went wrong (`EX_SOFTWARE`).
const FAILED: u8 = 70;

fn main() -> ExitCode {
    match run(&std::env::args_os().skip(1).collect::<Vec<_>>()) {
        Ok(code) => ExitCode::from(code),
        Err(message) => {
            eprintln!("prebuilt-test: {message}");
            ExitCode::from(FAILED)
        }
    }
}

fn run(args: &[OsString]) -> Result<u8, String> {
    let [path, program, args @ ..] = args else {
        return Err("usage: build-lock LOCK-FILE PROGRAM [ARGS...]".to_owned());
    };
    let shown = path.to_string_lossy();
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|error| format!("couldn't open the lock file, {shown}: {error}"))?;
    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(HELD),
        Err(TryLockError::Error(error)) => {
            return Err(format!("couldn't lock {shown}: {error}"));
        }
    }
    let stdin = file
        .try_clone()
        .map_err(|error| format!("couldn't pass on the lock on {shown}: {error}"))?;
    let status = Command::new(program)
        .args(args)
        .stdin(Stdio::from(stdin))
        .status()
        .map_err(|error| format!("couldn't run {}: {error}", program.to_string_lossy()))?;
    match (status.code(), status.signal()) {
        (Some(code), _) => match u8::try_from(code) {
            Ok(HELD) | Err(_) => Err(format!("{} exited {code}", program.to_string_lossy())),
            Ok(code) => Ok(code),
        },
        (None, Some(signal)) => Ok(u8::try_from(128 + signal).unwrap_or(FAILED)),
        (None, None) => Err(format!(
            "{} ended without a status",
            program.to_string_lossy()
        )),
    }
}
