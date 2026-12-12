# 0699. A Lichess write whose outcome is unknown is settled by reading Lichess, never by sending it again

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
A write to Lichess whose answer was lost or late, or that Lichess failed while answering, may
have been done (`CoreError::may_have_been_done`). Sent again, it may be done twice (a bulk
pairing's games, a team message) or refused for being done already (a join request answered),
and either way the person is told the opposite of what happened. Some reads, such as a game's
chat when its stream comes back, are asked for once and nothing will ask for them again.

## Decision
`settle` takes the write's failure, a message saying to look before trying again, and a `look`
that reads Lichess for the write's result. Found, the result is the write's answer; shown
undone, the original failure is returned, so the write may be sent again; when Lichess cannot be
read, the answer is the message as an `ErrorKind::Unavailable` error.

`read_again` reads Lichess again while it fails for now (`CoreError::is_transient`: offline,
timed out, unavailable or rate limited), backing off from one second to at most eight, within a
30-second budget (`SETTLE`); it returns the first other failure, or the last once the budget has
passed. `settle` reads through it, and so do reads nothing else will ask for again.

## Consequences
A write that may have been done is never sent again by this path; each caller supplies a `look`
that can tell its write from an earlier one. Settling a write or reading a game's chat may take
up to about 30 seconds while Lichess does not answer.

## Where
- `crates/kchess-core-lichess/src/lichess/settle.rs`: `settle`, `read_again`, `SETTLE`
- `crates/kchess-core-lichess/src/lichess/online/session/play.rs`: its game chat reads
- `crates/kchess-core-lichess/src/lichess/teams.rs`
- `crates/kchess-core-lichess/src/lichess/bulk_pairing.rs`
- `crates/kchess-core/tests/core/facade_online_play.rs`: `a_live_games_calls_reach_lichess_until_it_is_left`,
  which checks each game action (a move, resign, a chat line) is posted once; a chat line is read
  back from the game's chat only when the post's answer is lost
