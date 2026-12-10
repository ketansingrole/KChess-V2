# 0096. `check` compiles the fuzz targets on stable Cargo

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The fuzz targets (`fuzz/`) are their own workspace, which nothing else builds. They call the rules
and the readers, and a change to the rules once left every target but one failing to compile until
the weekly Fuzz run. Only `cargo fuzz run` needs `fuzz/`'s nightly toolchain.

## Decision
`check`, and `check-fast` when `fuzz/` or the members the targets build on change, runs
`cargo check` on the fuzz targets with stable Cargo, in `target/fuzz` so CI's build cache keeps
their dependencies.

## Consequences
A member the targets newly build on joins `FUZZED`.

## Where
- `tooling/xtask/src/check.rs`: `fuzz_targets`
- `tooling/xtask/src/check.rs`: `FUZZED`
