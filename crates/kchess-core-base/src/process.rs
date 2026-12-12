use tokio::process::{Child, Command};

pub fn spawn(command: &mut Command) -> std::io::Result<Child> {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    kchess_host::executables::spawn_child(|| command.spawn())
}
