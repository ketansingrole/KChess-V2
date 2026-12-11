# 0344. xtask runs commands with no input and stops one that prints nothing for too long

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A tool that asks a question waits for ever when nobody answers: cargo-llvm-cov offering to install
llvm-tools once held a local `check` for hours. A tool can also hang without a word (a download
from a server that stopped sending, a process waiting on another) and hold a run for hours.

The release build's link optimises the whole program as one (fat LTO, one codegen unit) and prints
nothing until it ends. On CI's macOS runner that took 8 minutes for 2026.11.9's package
(2026-11-22); five days later 2026.11.10's took 20, then more than 20 (stopped by the 20-minute
limit), then 29.5: twice the slowest.

With its output piped, cargo and its tools print without colour. Notarization (macOS) passes an
app-specific password on the command line, and a failure message is printed and kept in build logs.

## Decision
Every command xtask runs gets no input (`Stdio::null`), so a tool that asks a question fails at
once. Its output is passed through as it comes, and a command that prints nothing for `QUIET`
(20 minutes, longer than the quietest step xtask runs but the release build, far shorter than the
hours a stuck one cost) is stopped and fails with its name. `KCHESS_QUIET_MINUTES` sets another
limit; `run_quiet_for` takes the longer of that and its own, and the release build uses
`RELEASE_BUILD_QUIET` (60 minutes). The job's own `timeout-minutes` still ends a real hang. Only
the command itself is killed: what it started is left to stop as its parent goes.
`CARGO_TERM_COLOR=always` is set when this terminal shows colour and the caller set none.
`run_redacted` names the secrets among its arguments `<redacted>` in any failure message; it
exists only on macOS, where notarization uses it, and in tests on any Unix.

## Consequences
A new step known to be quieter than any other passes its own limit to `run_quiet_for` rather than
raising `QUIET`. A command run with a secret goes through `run_redacted`, never `run`.

## Where
- `tooling/xtask/src/util.rs`: `run`
- `tooling/xtask/src/util.rs`: `run_quiet_for`
- `tooling/xtask/src/util.rs`: `run_redacted`
- `tooling/xtask/src/util.rs`: `QUIET`
- `tooling/xtask/src/util.rs`: `RELEASE_BUILD_QUIET`
- `tooling/xtask/src/util.rs`: `run_watched`
- `tooling/xtask/src/util.rs`: `a_failed_command_does_not_show_its_secret`
- `tooling/xtask/src/package/mod.rs`: the release build's `run_quiet_for`
- `tooling/xtask/src/package/mac.rs`: notarization's `run_redacted`
