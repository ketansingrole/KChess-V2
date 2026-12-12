# 0713. No call that waits outside the main thread runs while a frame draws, and the end-to-end tests fail on one

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Calls that wait on something outside the main thread (the system, the core, the clipboard, the
disk) each cost from a fraction of a millisecond to many. A view that made one on every frame
took the analysis board's frames from 1.4 to 9 ms (#211: the voice bar asking macOS about the
microphone), and no test noticed for nine days.

## Decision
- Such a call reports itself with `slow_calls::call`, naming what it asks. `call`, and the
  functions that make it, are `#[track_caller]`, so the report names the view that asked.
- The end-to-end tests draw every frame inside `slow_calls::drawing`, which fails the test when the
  frame made such a call, naming each and where. The check is compiled only with `test` or this
  crate's `test-support` feature, which the app's tests turn on; elsewhere `call` does nothing.
- A view reads the value once (when the page opens, the window comes back or a setting changes)
  and keeps it for drawing.

## Consequences
Every page, panel and dialog the end-to-end tests open is checked on every pull request, on each
platform. A new call that waits outside the main thread must call `slow_calls::call`, or the
check cannot see it; a view that needs its answer while drawing keeps an earlier read.

## Where
- `crates/kchess-ui-app/src/slow_calls.rs`: `call`, `drawing`
- `crates/kchess-ui-app/src/core.rs`: `AppCore::request_now`, `AppCore::close`
- `crates/kchess-ui-app/src/prefs.rs`: `take_file`
- `apps/gpui/src/links.rs`, `apps/gpui/src/palette/render.rs`: the clipboard
- `apps/gpui/src/e2e/mod.rs`: frames drawn inside `drawing`
- `crates/kchess-ui-app/Cargo.toml`, `apps/gpui/Cargo.toml`: the `test-support` feature
