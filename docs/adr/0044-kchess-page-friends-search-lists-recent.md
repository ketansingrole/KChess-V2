# 0044. Following's search lists recent players, not the ones followed

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The players followed are listed on the page already.

## Decision
The field to follow a player by offers the recent Lichess players as its known group, not the followed ones.

## Consequences
Listing the followed players there would repeat the page under the field.

## Where
- `crates/kchess-page-friends/src/lib.rs`: `impl Render for FriendsPage`
