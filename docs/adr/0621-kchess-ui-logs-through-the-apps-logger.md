# 0621. kchess-ui logs through the logger the app gives it, and to stderr without panicking

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
`kchess-ui` is KChess's design system over GPUI Kit and never depends on the app: what it needs
from it (where log lines go, which theme Settings chose) the app passes in. `eprintln!` panics
when stderr is gone.

`kchess-updater` logs the same way. Its lines come from deep in a download's retries and an
install's cleanup, on the updater's own threads; a sink handed down through each of those calls
would change every one of them for the same function.

## Decision
The app sets `Logger` as a global (`cx.set_global(Logger(log::write))`) and `log` writes through
it. Until one is set, `log` writes to stderr with `writeln!`, ignoring a failure, never with
`eprintln!`.

The app names the updater's log once, before its first update work
(`kchess_updater::log::set(crate::log::write)` in `apps/gpui/src/updates.rs`), as a
process-wide `OnceLock`: the first sink set stays, since the process has one log. Until one is
set (the updater's own tests), lines go to stderr with `writeln!`, never `eprintln!`.

## Consequences
Logging from `kchess-ui` never panics and never needs the app crate. A line logged before the app
sets its logger reaches only stderr.

## Where
- `crates/kchess-ui/src/lib.rs`: `Logger`, `log`
- `crates/kchess-ui-app/src/log.rs`: `write` (it too writes to stderr with `writeln!`, never
  `eprintln!`)
- `crates/kchess-updater/src/log.rs`: `set`, `write`, `Sink`
- `apps/gpui/src/updates.rs`
