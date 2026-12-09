# 0059. The readers of what Lichess and Chess.com send are a pure crate of their own

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Reading Lichess stream events, failed Lichess responses and Chess.com archive games is not chess rules, so it is not the domain's. Each reader is called by one core service crate (`kchess-core-lichess`, `kchess-core-chesscom`). They do no I/O and are made of the domain's rules (PGN, openings, speeds, the calendar).

## Decision
They live in `kchess-readers`, not in their services, so `fuzz/` runs them and the domain's rules corpus pins the Lichess readers (`crates/kchess-readers/tests/rules_corpus.rs`) without the core's network stack, store and keyring.

## Consequences
`kchess-readers` must not take on I/O or the core's dependencies; anything that does belongs in the service crate.

## Where
- `crates/kchess-readers/src/lib.rs`: `crate`
- `crates/kchess-readers/src/chesscom.rs`: `module`
