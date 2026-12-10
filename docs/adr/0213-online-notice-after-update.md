# 0213. A notice from the live game is pushed once the current update is over

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A notice pushed while the window is still being updated, as it is when told from a button's
click, was dropped: Start with a game the core refuses, or a challenge while a game is on, showed
nothing.

## Decision
`notice` defers pushing to the active window, or the first window, until the current update
ends.

## Consequences
Every notice from the online state goes through `notice`; a notice appears one update late.

## Where
- `crates/kchess-page-online/src/state/mod.rs`: `notice`
