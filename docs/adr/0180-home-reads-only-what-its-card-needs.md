# 0180. Home reads only the computer session, caches its newest games by revision, and keeps its card when a read fails

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Home's board card shows the computer game left unfinished, else the last game played. The whole
library would carry that session too, but reading it replays every played game. Home also drew
its recent games by sorting every played game on every frame. A read of the session can fail;
`Live` logs the failure and keeps no new value.

## Decision
- When the page is shown, Home reads the computer session alone (`calls::Session` with
  `SessionKind::Computer`, through `Live`), never the whole library.
- The newest played games are worked out again only when the played games' revision changes
  (`HomePage::with_recent`), and only those few are copied out of the played games.
- A failed read of the session leaves the card as it was: no answer is not the game being over
  (`HomePage::adopt_continue` returns when `Live::value` has none).

## Consequences
Showing Home costs one small read and no replay of the played games. A change to the played
games must bump their revision, or Home keeps showing the old list. An unfinished game stays on
the card through a failed read until a later read says it ended.

## Where
- `crates/kchess-page-home/src/lib.rs`: `HomePage::refresh`, `HomePage::adopt_continue`, `HomePage::with_recent`, `played_games`, `newest`
- `crates/kchess-ui-app/src/live.rs`: `Live::value`
- `crates/kchess-ui-app/src/played.rs`: `revision`
