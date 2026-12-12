# 0740. The Lichess service's integration tests are one test binary in its own crate

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The Lichess service's integration tests ran in `kchess-core`'s, so an edit to them rebuilt the
whole core before they could run. [0014](0014-kchess-core-chesscom-test-binary.md) records the same
for the Chess.com client.

## Decision
They build against `kchess-core-lichess` alone, as one binary (`tests/lichess/main.rs` with its
modules), sharing the fixtures (`kchess_core_testkit::lichess_http`) and helpers of
`kchess-core-testkit`. What starts a `Core` stays in `kchess-core`'s tests.

## Consequences
New Lichess service tests are modules of that binary, not new test targets or tests in
`kchess-core`.

## Where
- `crates/kchess-core-lichess/tests/lichess/main.rs`: `crate`
- `crates/kchess-core-testkit/src/lichess_http.rs`: the shared fixtures
