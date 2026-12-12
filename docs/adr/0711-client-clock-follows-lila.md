# 0711. The online clock follows lila's clockCtrl: the server's times rule, the client counts from them, and every step takes `now`

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Lichess sends a game's authoritative clock times with each move and on reconnect; between them
the client has to count down on its own. lila's client clock (`clockCtrl`) does this by keeping
the last times the server sent and the moment they arrived, and working out the time left from
the time since. Lichess also warns a player once when their clock drops under a low-time
threshold worked out from the game's initial time.

## Decision
- `ClockState` keeps the server's last times (`SetData`), which side is ticking and when they
  arrived (`last_update`, pushed later by the server's `delay_centis`). `ClockState::remaining`
  subtracts the time since from the ticking side only, never below zero; `ClockState::pause`
  freezes both sides at what remains.
- Every transition (`set`, `pause`, `remaining`, `low_time_alert`) takes `now` as an argument and
  reads no clock itself, so the state is plain, serializable data and the rules are
  deterministic and testable without waiting.
- `low_time_threshold` follows lila's low-time threshold: 12.5% of the initial time, at least
  10 seconds, for games of a minute or more; 20% of it, at least 2 seconds, for shorter ones; never
  more than 60 seconds. `ClockState::low_time_alert` answers true once per side as its clock
  drops under it, and a new `set` with that side ticking arms it again.
- The games played here (Play with computer, Over the board) sound the low-time warning as an
  online game does: once as a side's clock falls to the threshold, and again only after an
  increment took that clock back above it. `LowTime` keeps one warned flag per side, set while the
  clock is at or under the threshold and cleared when it stands above; a clock of zero or less, or
  an initial time of zero, never warns.

## Consequences
A change to the clock keeps the server's times authoritative: nothing counted here outlives the
next `set`. Code that shows or sounds a clock passes the current time in; reading a clock inside
`ClockState` would make its tests depend on wall time. The games played here sound the same
warning from the same threshold, so a change to `low_time_threshold` changes both.

## Where
- `crates/kchess-domain/src/training/clock.rs`: `ClockState`, `SetData`, `Sides`, `low_time_threshold`
- `crates/kchess-page-online/src/state/mod.rs`: the online game's `clock`
- `crates/kchess-ui-board/src/game/low_time.rs`: `LowTime`
