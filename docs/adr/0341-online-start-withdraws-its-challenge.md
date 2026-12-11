# 0341. A challenge a start created is withdrawn when the start is cancelled or dropped

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A start posts a challenge to a player or to Lichess's computer, then waits for Lichess's
answer. Lichess may already have created the challenge when the start is cancelled, so cutting
the request short leaves a challenge open with nobody to withdraw it. A start's caller can also
go away (a window that closed, a call cancelled through the service), dropping the start at its
await; such a start once left its event stream running with nobody to tell, and its challenge
open on Lichess. Lichess's computer starts its game at once, and the id it answers is the game's;
cancelling that id aborts the game. Either way the event stream the start opened brings the game
to the board. A server may finish creating the challenge just as Cancel arrives.

## Decision
- The creation runs on its own task, not under the start's cancellation token
  (`OnlineSession::challenge`): a start dropped by its caller still learns the id.
- The created id and its login wait in `Created` until the start claims it. Once cancelled, the
  creation withdraws it itself; a start dropped before it claims it withdraws it from `Abandoned`'s
  `drop`, which cancels the start first (`OnlineSession::end_start`) so that exactly one of the two
  sees the id.
- A failed or abandoned start cancels its event stream, as the window never started its game,
  releases the controller and starts the lobby stream again (`OnlineSession::end_start`).
- Once claimed, the start checks its token and keeps the challenge as pending in one step under
  the state lock: Cancel cancels the token under that lock and withdraws the pending challenge,
  so a check made apart from the keeping could miss it. A start found cancelled withdraws the
  challenge it claimed.

## Consequences
Nothing may cut a challenge's creation short by the start's token, and every path that ends a
start before it answers must end it through `end_start` and leave the unclaimed id to be
withdrawn. A change to how a pending challenge is kept must stay under the same lock as Cancel.

## Where
- `crates/kchess-core-lichess/src/lichess/online/session/start.rs`: `OnlineSession::start`, `OnlineSession::start_inner`, `OnlineSession::challenge`, `OnlineSession::end_start`, `Abandoned`, `Created`
- `crates/kchess-core-lichess/src/lichess/online/session/sessions.rs`: `OnlineSession::cancel_for_start`
