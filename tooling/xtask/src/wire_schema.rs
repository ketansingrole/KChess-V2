use std::process::Command;

use crate::util;

pub fn write() -> util::Result {
    util::run_with(
        Command::new("cargo")
            .args(["test", "-p", "kchess-contracts", "--test", "wire_schema"])
            .env("KCHESS_WRITE_WIRE_SCHEMA", "1"),
    )
}
