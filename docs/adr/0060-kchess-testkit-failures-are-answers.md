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
`unwrap`. Tests may still unwrap. Libraries only tests link (whose helpers fail a test with
`expect`) and xtask's program are exempt. Code that other crates' tests build through a
`test-support` feature allows `unwrap` item by item: a crate-wide exception would be off in every
workspace run, which builds the tests' features too. The check strips the workspace root as
`cargo metadata` names it, since on Windows the canonical root is a `\\?\` path Cargo's paths do
not start with.

## Where
- `crates/kchess-background/src/lib.rs`: crate attributes
- `crates/kchess-testkit/src/lib.rs`: crate attributes
- `crates/kchess-voice/src/lib.rs`: crate attributes
- `crates/kchess-voice/src/main.rs`: crate attributes
- `tooling/xtask/src/check.rs`: `DENY_UNWRAP`
- `tooling/xtask/src/check.rs`: `unwrap_free_roots`
- `tooling/xtask/src/check.rs`: `every_crate_root_denies_unwrap_outside_tests`
- `crates/kchess-page-home/src/lib.rs`: crate attributes
- `crates/kchess-page-players/src/lib.rs`: crate attributes
- `crates/kchess-page-tournaments/src/lib.rs`: crate attributes
- `crates/kchess-recognise/src/lib.rs`: crate attributes
- `crates/kchess-page-local/src/lib.rs`: crate attributes
- `crates/kchess-page-settings/src/lib.rs`: crate attributes
- `crates/kchess-page-history/src/lib.rs`: crate attributes
- `crates/kchess-delta/src/lib.rs`: crate attributes
- `crates/kchess-page-practice/src/lib.rs`: crate attributes
- `crates/kchess-client/src/lib.rs`: crate attributes
- `crates/kchess-ui-audio/src/lib.rs`: crate attributes
- `crates/kchess-service/src/lib.rs`: crate attributes
- `crates/kchess-core-base/src/lib.rs`: crate attributes
- `crates/kchess-core-engine/src/lib.rs`: crate attributes
