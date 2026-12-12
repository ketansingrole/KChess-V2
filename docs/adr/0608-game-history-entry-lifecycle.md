# 0608. A session's Game history entry starts at its first move, and is closed, stopped or removed by the archive

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
A game session keeps one Game history entry up to date while it is played. A session can sit for
days between replacing the previous game and its first move, and History and Home order games by
`startedAt`, newest first. A resumed game was saved in an earlier run, so the session starts
without having seen any play of its own. A clock game has no result of its own: an unfinished one
is not one the player gave up.

## Decision
`State::save` sets the entry's `startedAt` to the moment of the first move when history holds no
entry for the identity yet, not to when the identity was made. `State::init` with `resume` marks
the session as having had play when history already holds the entry, so taking back its only move
removes that entry. A reset (`State::reset`) closes the entry of the game as it stands: an entry
with the same moves keeps its own details and takes the result the game reached since, or keeps
the result it had; an entry whose moves differ is saved afresh from the game. A game closed
unfinished is given the "stopped before the game ended" reason, except on the clock
(`HistoryKind::Clock`), which keeps its own reason. `Host::now` is milliseconds since the epoch.

## Consequences
A change to when an identity is made must keep `startedAt` at the first move, or History sorts
waiting sessions above games played since. A resume path that skips `State::init` leaves an entry
that taking back the only move cannot remove.

## Where
- `crates/kchess-domain/src/games/archive.rs`: `State::save`, `State::reset`, `State::init`, `Host`, `tests::a_reset_closes_the_entry_with_the_games_result`
- `crates/kchess-page-history/src/lib.rs`: the sort by `started_at`
- `crates/kchess-page-home/src/lib.rs`: the sort by `started_at`
