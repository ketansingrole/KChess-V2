# 0014. The Chess.com client's integration tests are one test binary in its own crate

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The Chess.com client's integration tests ran in `kchess-core`'s, so an edit to them rebuilt the whole core before they could run.

## Decision
They build against `kchess-core-chesscom` alone, as one binary (`tests/chesscom/main.rs` with its modules), sharing the loopback server of `kchess-core-testkit`.

## Consequences
New Chess.com tests are modules of that binary, not new test targets or tests in `kchess-core`.

## Where
- `crates/kchess-core-chesscom/tests/chesscom/main.rs`: `crate`
