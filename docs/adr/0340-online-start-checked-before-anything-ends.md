# 0340. A game asked for is refused by Lichess's rules before anything running ends, and a correspondence game is left to the idle stream

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Starting a game ends whatever seek or challenge is running (`cancel_for_start`) and opens a new
event stream. Lichess refuses a game from a set-up position unless it is a casual direct
challenge, allows Blitz and slower for direct challenges and Rapid and slower for public seeks
through the Board API, and plays its computer as it plays a direct challenge, under the same
clock rules. A game against its computer is never rated. A correspondence game runs for days, so
nobody waits for it to be accepted.

## Decision
- `OnlineSession::start` checks the request before it calls `cancel_for_start`: a refused
  request leaves the seek or challenge already running alone, and opens no stream.
- A game against Lichess's computer counts as direct (`direct`), and is never rated
  (`ai_body` leaves `rated` out), so asking for one from a set-up position is not refused for
  being rated.
- A correspondence start creates its game or seek and returns at once: its stream is cancelled
  and the idle lobby stream (`start_lobby`) reports when it is accepted
  (`OnlineSession::start_correspondence`).
- The arena form (`CreateArena::playable_here`) warns when its clock is faster than
  `can_board_seek` allows: Lichess lets third-party apps play only Rapid and Classical arena games.

## Consequences
A check added to a start must come before `cancel_for_start`. A change to which clocks Lichess
allows its computer changes `direct` here and in the find-a-game form (0298). Nothing may wait on
a correspondence game's acceptance.

## Where
- `crates/kchess-core-lichess/src/lichess/online/session/start.rs`: `OnlineSession::start`, `OnlineSession::start_correspondence`, `ai_body`
- `crates/kchess-domain/src/records/time_control.rs`: `can_direct_challenge`, `can_board_seek`
- `crates/kchess-page-tournaments/src/create.rs`: `CreateArena::playable_here`
