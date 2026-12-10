# 0096. Clippy runs twice: every target with the benchmarks, then the app as it ships

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Nothing else builds the app's frame benchmarks (`kchess-gpui/bench`), and they once stopped
compiling unnoticed when the pages they drive changed. A workspace run unifies features: `bench`
turns `embedded-core` on, and the tests' `test-support` reaches every UI crate, so the app as it
ships was otherwise built only by packaging and never linted; `kchess-ui-app`'s shipped code once
failed clippy unseen on `main`. The second run takes 5 s with the UI crates to check, 2–3 s after a
one-file edit in `kchess-ui-app` (a Mac, 2026-12-03). From 2026-11-13 to 11-20, two more clippy
runs (`--lib`, then the shipped programs' `--bins`) enforced the ban on `unwrap` and `expect`:
`check-fast` never ran them, two pull requests went red in CI on an `expect()`, and their own
flags made each run re-check every member.

## Decision
`check` and `check-fast` share one pair of clippy runs: the workspace's every target with
`kchess-gpui/bench`, then the app's `KChess` program alone, without `embedded-core` or the tests'
features. The ban on `unwrap` and `expect` lives in each crate root (ADR 0060), not in clippy flags.

## Consequences
A lint that only some code must meet goes in that code's crate root, not in another clippy run.

## Where
- `tooling/xtask/src/check.rs`: `clippy_workspace`
- `tooling/xtask/src/check.rs`: `lints`
