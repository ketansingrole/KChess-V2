# 0060. Library and program code answers a failure instead of panicking

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
A failure in KChess is an answer to report, never a panic. `unwrap` and `expect` turn a failure
into a panic, so they are kept to tests.

## Decision
Each crate root denies `clippy::unwrap_used` and `clippy::expect_used` outside tests
(`#![cfg_attr(not(test), deny(...))]`).

## Consequences
Non-test code returns or reports errors; a fallback such as `unwrap_or_default` replaces
`unwrap`. Tests may still unwrap.

## Where
- `crates/kchess-background/src/lib.rs`: crate attributes
- `crates/kchess-testkit/src/lib.rs`: crate attributes
- `crates/kchess-voice/src/lib.rs`: crate attributes
- `crates/kchess-voice/src/main.rs`: crate attributes
