# 0294. kchess-cli answers every failure with a message and an exit code, never a panic, and opens the core only for commands that need it

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
`kchess-cli` is run from scripts and pipes. A panic there is not an answer a script can read.
`println!` panics when the reader has gone, as in `kchess-cli … | head -1`. A step a command
takes on its way out (stopping an analysis, stopping watching) can fail after the command did
its work. Opening the core takes a moment, which a mistyped command or an offline answer
(`help`, `version`, `methods`, `opening`, `position`) should not wait for.

## Decision
Outside tests the crate denies `clippy::unwrap_used` and `clippy::expect_used`: every failure is
a `Result<_, String>` that `main` prints as `[cli] Command failed: …` with a failing exit code.
Results reach stdout through `print`, which writes with `writeln!` and ignores a closed pipe, so
the output ends quietly. A step on the way out goes through `told_if_failed`: its failure is
printed to stderr and does not fail the command. `run` refuses an unknown command, naming the
nearest known one, and answers the commands that need no core before `with_core` opens it. The
core's diagnostics (warnings and errors, redacted by `kchess_host::redact`) go to stderr through
`log`, so JSON on stdout stays usable in pipelines.

## Consequences
New output goes through `print` or `print_json`, never `println!`. A new command that can be
answered offline is answered in `run`, not in `with_core`.

## Where
- `apps/cli/src/main.rs`: crate attributes, `print`, `print_json`, `told_if_failed`, `run`, `with_core`, `main`
- `apps/cli/src/core.rs`: `log`
