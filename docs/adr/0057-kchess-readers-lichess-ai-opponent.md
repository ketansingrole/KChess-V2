# 0057. A Lichess game event's opponent id may be null

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Lichess sends `"id": null` for an AI opponent in a `gameStart` event. Rejecting it as unreadable kept games against the AI from opening.

## Decision
`GAME_OPPONENT` checks `id` as `Check::Nullable`, unlike other optional keys, which may be absent but not null.

## Consequences
Tightening the event schema must keep a null opponent id valid.

## Where
- `crates/kchess-readers/src/lichess/events.rs`: `GAME_OPPONENT`
- `crates/kchess-readers/src/lichess/events.rs`: `a_game_against_the_lichess_ai_starts_with_a_null_opponent_id`
