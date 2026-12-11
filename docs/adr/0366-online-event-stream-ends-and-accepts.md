# 0366. The account's event stream removes an accepted challenge at its game's start and ends the board's game at its finish

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
When a challenge is accepted, Lichess sends no event about the challenge: only a `gameStart` for
a game with the challenge's id. Lichess may also send a game's `gameFinish` on the account's
event stream before the game's own board stream ends, and the window offers a new game as soon
as it hears of the finish.

## Decision
- Every `gameStart` removes the challenge of the same id from the inbox
  (`OnlineSession::challenge_became_game`).
- A `gameFinish` for the board's game ends it at once (`State::end_live`), clears it as the
  protected game, frees engine help and opens a queued game, as the game's own final state would.

## Consequences
A challenge must not wait for an answer event to leave the inbox. Ending the board's game must
not depend on which stream reports the finish first.

## Where
- `crates/kchess-core-lichess/src/lichess/online/session.rs`: `OnlineSession::on_event_stream`, `OnlineSession::challenge_became_game`
- `crates/kchess-core-lichess/src/lichess/online/state.rs`: `State::end_live`
