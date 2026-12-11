# 0562. Core tests compare a method's answer with its recorded JSON bytes

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Frontends read the core's answers as JSON bytes: field names and their order, `null` against an
absent field, and an integer against `1.0` all matter to them. Replacing an answer's Rust type
(a contract type in place of `serde_json::Value`, or of a mirror type) can change those bytes
without any Rust caller noticing.

## Decision
Core tests compare a method's serialized answer, byte for byte, with a recording kept in the
testing crate's `tests/wire/<name>.json`. One implementation serves every core crate: a test
binary expands `wire_recordings!()`, which gives it `assert_wire` and `assert_wire_steady` on its
own crate's `tests/wire` (through `CARGO_MANIFEST_DIR`), and `assert_recorded` for another crate's
recording, as `kchess-core`'s tests read `kchess-core-lichess`'s. `assert_wire_steady` first
replaces values that change from run to run (times, temporary paths) with one of the same kind.
`KCHESS_WRITE_WIRE=1` writes the recordings instead of comparing.

## Consequences
To change an answer's type safely, record with `KCHESS_WRITE_WIRE=1` on the code being replaced,
then change it and run the test again without the variable: a failure means the bytes a frontend
reads changed. A recording rewritten after the change proves nothing.

## Where
- `crates/kchess-core-testkit/src/wire.rs`: `wire_recordings!`, `assert_recorded`, `steadied`
- `crates/kchess-core-lichess/tests/lichess/main.rs`: `wire_recordings!()`
- `crates/kchess-core-engine/tests/support/mod.rs`: `wire_recordings!()`
- `crates/kchess-core/tests/support/mod.rs`: `wire_recordings!()`
- `crates/kchess-core-voice/tests/voice/main.rs`: `wire_recordings!()`
