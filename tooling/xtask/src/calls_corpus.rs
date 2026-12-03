//! `cargo xtask calls-corpus`: writes again the sample of each core method that
//! `kchess-contracts/tests/calls_corpus.rs` reads back from its JSON. It runs the workspace's
//! tests and the app's with the core recording every call that answered (`KCHESS_RECORD_CALLS`,
//! `kchess_core::record`), then has that test keep the smallest sample of each method
//! (`KCHESS_WRITE_CORPUS=1`) and list the methods no suite called.

use std::process::Command;

use crate::util;

pub fn write() -> util::Result {
    let folder = util::root().join("target/calls-recorded");
    if folder.exists() {
        std::fs::remove_dir_all(&folder)
            .map_err(|cause| format!("{}: {cause}", folder.display()))?;
    }
    // A test that fails still recorded its calls: the corpus is written from what ran.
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
