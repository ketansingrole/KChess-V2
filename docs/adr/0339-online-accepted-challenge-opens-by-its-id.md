# 0339. An accepted real-time challenge opens by its id at once, and challenge answers are read as JSON

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A challenge's game has the challenge's id. The event stream that would announce the game may
belong to another connected account than the one the challenge was sent to. Another game may
take the board between the accept and the open. Lichess's accept, decline and cancel answers
carry nothing KChess uses, but every other answer is checked to be JSON; `IgnoredAny` would
accept nesting deeper than serde_json's limit.

## Decision
- `OnlineSession::accept_challenge` accepts as the account the challenge was sent to and, for a
  real-time game, opens it at once by the challenge's id (`attach`) rather than waiting for an
  event stream. When the open fails because another real-time game holds the board, the
  accepted game counts as played elsewhere (`started_elsewhere`).
- `OnlineSession::challenge_post` reads the answer as a `Value` and drops it.

## Consequences
A change to how an accepted game opens must keep working when no stream of the challenge's
account is open. An answer read only to be dropped is still read as `Value`, not `IgnoredAny`.

## Where
- `crates/kchess-core-lichess/src/lichess/online/session/start.rs`: `OnlineSession::accept_challenge`, `OnlineSession::challenge_post`
