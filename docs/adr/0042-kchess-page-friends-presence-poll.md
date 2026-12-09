# 0042. Following polls presence every 20 seconds while it exists

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Asking who is online is cheap: a small request per fifty players (`PRESENCE_CHUNK`).

## Decision
`FriendsPage::new` starts a timer that polls presence every `PRESENCE_EVERY` (20 s), held in `_poll`, so it stops with the page.

## Consequences
The poll's cost grows with the players followed; a costlier presence request would need a slower poll.

## Where
- `crates/kchess-page-friends/src/lib.rs`: `FriendsPage::new`
