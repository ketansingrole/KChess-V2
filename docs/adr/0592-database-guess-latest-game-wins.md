# 0592. The Database page opens only the game asked for last to guess its moves

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Guessing a game's moves from the Database page first asks the core for the game's PGN
(`GameDbGame`), then opens it in Guess the Move. The core answers these requests in any order.
When the request tasks were left to run on their own, asking for game A and then game B opened B
and then A: the earlier answer, arriving later, replaced the game the player had chosen last.

## Decision
`DatabasePage::guess` keeps its request task in the page's `guessing` field. A new request
replaces it, and dropping the earlier task cancels it, so an earlier request's answer opens
nothing. The task lives until the game opens or fails to.

## Consequences
Any other way of opening a game for guessing from this page must go through `guessing` (or its
own single slot), never a detached task. Only the latest request's failure is told.

## Where
- `crates/kchess-page-database/src/lib.rs`: `DatabasePage`
- `crates/kchess-page-database/src/games.rs`: `DatabasePage::guess`
