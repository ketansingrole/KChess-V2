//! Child processes the core starts (the engine, its probe, the voice helper) are console
//! programs. On Windows one started by a process with no console of its own, such as the
//! detached service, gets a new console window; `spawn` keeps it hidden.

use std::time::Duration;

use tokio::process::{Child, Command};

/// How long `spawn` keeps retrying a busy executable, in all.
const BUSY_FOR: Duration = Duration::from_secs(1);

/// Starts `command` without a console window on Windows.
///
/// On Linux, a process forked elsewhere in this process while the executable was still open for
/// writing (a fresh copy or download) holds that descriptor until it execs, and `execve` fails
/// with `ETXTBSY` meanwhile. The window is brief, so a busy spawn is retried for up to
/// `BUSY_FOR`; callers are synchronous, so the waits block (only ever on this error).
pub fn spawn(command: &mut Command) -> std::io::Result<Child> {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let started = tokio::time::Instant::now();
    let mut delay = Duration::from_millis(5);
    loop {
        match command.spawn() {
            Err(cause)
                if cause.kind() == std::io::ErrorKind::ExecutableFileBusy
                    && started.elapsed() < BUSY_FOR =>
            {
                std::thread::sleep(delay);
                delay = (delay * 2).min(Duration::from_millis(200));
            }
            spawned => return spawned,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

}
