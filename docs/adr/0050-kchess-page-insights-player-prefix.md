# 0050. Insights names a downloaded player in the account choice by "db:" and their database's id

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The account choice offers synced accounts (Lichess names, and Chess.com ones as `name@chess.com`) and players whose games were downloaded into a database. Both share one select, keyed by a string.

## Decision
A downloaded player's key is `PLAYER` (`db:`) followed by their database's id; `player_database` strips the prefix to tell a player from an account. No account name can start with `db:`.

## Consequences
The split relies on account names never starting with `db:`; an account source whose names could would need another key.

## Where
- `crates/kchess-page-insights/src/page.rs`: `PLAYER`, `InsightsPage::sources`, `InsightsPage::player_database`
