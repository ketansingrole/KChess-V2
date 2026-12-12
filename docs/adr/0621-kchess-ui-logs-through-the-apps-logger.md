# 0621. kchess-ui logs through the logger the app gives it, and to stderr without panicking

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
`kchess-ui` is KChess's design system over GPUI Kit and never depends on the app: what it needs
from it (where log lines go, which theme Settings chose) the app passes in. `eprintln!` panics
when stderr is gone.

## Decision
The app sets `Logger` as a global (`cx.set_global(Logger(log::write))`) and `log` writes through
it. Until one is set, `log` writes to stderr with `writeln!`, ignoring a failure, never with
`eprintln!`.

## Consequences
Logging from `kchess-ui` never panics and never needs the app crate. A line logged before the app
sets its logger reaches only stderr.

## Where
- `crates/kchess-ui/src/lib.rs`: `Logger`, `log`
- `crates/kchess-ui-app/src/log.rs`: `write` (it too writes to stderr with `writeln!`, never
  `eprintln!`)
