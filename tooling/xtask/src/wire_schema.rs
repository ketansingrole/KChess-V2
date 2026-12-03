//! `cargo xtask wire-schema`: writes again `kchess-contracts/wire_schema.json`, the JSON Schema of
//! everything that crosses the core service's socket (`kchess_contracts::wire`). Its test
//! (`kchess-contracts/tests/wire_schema.rs`) fails until the file holds what the types make, so
//! run this when you change a type that crosses the wire on purpose, and read the diff it leaves.

use std::process::Command;

use crate::util;

pub fn write() -> util::Result {
    util::run_with(
        Command::new("cargo")
            .args(["test", "-p", "kchess-contracts", "--test", "wire_schema"])
            .env("KCHESS_WRITE_WIRE_SCHEMA", "1"),
    )
}
