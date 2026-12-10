# 0411. Local play and the analysis board are made a moment after the window shows

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Making a page is most of the first opening of Local play and the analysis board: reading their
sessions and the board game's history places. Every other page's first opening is its first
frame, which making it ahead does not change. Making every page ahead was measured at 1.8 MiB.

## Decision
- `PREWARMED` holds the two pages whose making is most of their first opening. They are made,
  without being shown, `PREWARM_AFTER` (1.5 s) after the window opens, past its first frames.
- Nothing a page does before it is shown reaches the engine or the network, so making it ahead
  starts no work.
- Under test the timer is off: the end-to-end tests make them only when a test asks (`prewarm`),
  so each test opens its pages as it did before.

## Consequences
A page added to `PREWARMED` must still do nothing before it is shown that reaches the engine or
the network. Moving the delay earlier competes with the window's first frames.

## Where
- `apps/gpui/src/shell.rs`: `PREWARMED`, `PREWARM_AFTER`, `Workspace::new`, `Workspace::prewarm`, `prewarm`
