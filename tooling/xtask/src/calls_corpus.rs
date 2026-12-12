use std::process::Command;

use crate::util;

pub fn write() -> util::Result {
    let folder = util::root().join("target/calls-recorded");
    if folder.exists() {
        std::fs::remove_dir_all(&folder)
            .map_err(|cause| format!("{}: {cause}", folder.display()))?;
    }
    let recorded = |args: &[&str]| {
        let mut command = Command::new("cargo");
        command.args(args).env("KCHESS_RECORD_CALLS", &folder);
        if let Err(failed) = util::run_with(&mut command) {
            eprintln!("{failed}: writing the corpus from the calls that were made");
        }
    };
    recorded(&["nextest", "run", "--workspace", "--no-fail-fast"]);
    recorded(&["test", "-p", "kchess-gpui"]);
    util::run_with(
        Command::new("cargo")
            .args([
                "test",
                "-p",
                "kchess-contracts",
                "--test",
                "calls_corpus",
                "--",
                "--nocapture",
            ])
            .env("KCHESS_RECORD_CALLS", &folder)
            .env("KCHESS_WRITE_CORPUS", "1"),
    )
}
