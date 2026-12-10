//! Child processes the core starts (the engine, its probe, the voice helper) are console
//! programs. On Windows one started by a process with no console of its own, such as the
//! detached service, gets a new console window; `spawn` keeps it hidden.

use tokio::process::{Child, Command};

pub fn spawn(command: &mut Command) -> std::io::Result<Child> {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    kchess_host::executables::spawn_child(|| command.spawn())
}
