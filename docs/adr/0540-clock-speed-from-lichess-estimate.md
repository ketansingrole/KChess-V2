# 0540. Every clock's speed comes from Lichess's estimate and bounds in one domain module

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
KChess gives games a speed (UltraBullet to Correspondence) from many sources: PGN `TimeControl` headers from Lichess, Chess.com and FIDE, Chess.com daily games, and the Board API's limits. Lichess estimates a game's length as the base time plus forty increments, and each bound starts the next speed: 30 s starts Bullet, 180 s Blitz (179 s is still Bullet), 480 s Rapid and 1500 s Classical. Chess.com writes a daily game as `1/86400`, a move in each day-long period; read as a 24-hour clock it would be one classical game. A base or increment near `u64::MAX` overflowed `base + 40 * increment` in whole seconds, a panic in a debug build, in the game database's reader.

The Board API takes a public seek (`POST /api/board/seek`) only from Rapid and slower, and a direct
challenge (`POST /api/challenge/{username}`) only from Blitz and slower. The estimate behind both
is Lichess's: the initial time plus 40 increments, for a clock set in minutes.

## Decision
`crates/kchess-domain/src/time_control.rs` is the one reader of a PGN `TimeControl` and holds the one rule for a clock's speed: `estimated_seconds` and the bounds in `STARTS`, used by `speed` and `at_least`. Callers with more to go on (a Chess.com daily game, the Board API's limits) build on it rather than keep bounds of their own. A clock is never correspondence; no clock, or periods of one move each, is. The estimate is computed in `f64` from the seconds as written, which are far under `f64`'s exact range for any real control, so a huge control reads as Classical instead of overflowing; an estimate that is not a number reads as Classical.

`records::time_control` turns minutes into seconds and asks that one rule (`estimated_seconds`,
`speed`, `at_least`) with `Speed::Rapid` for a seek and `Speed::Blitz` for a challenge; it keeps no
bounds of its own.

## Consequences
A change to the bounds or the estimate must change them here and match Lichess; no caller may keep its own copy. The estimate must stay in floating point, or checked arithmetic, so no written control can overflow it.

## Where
- `crates/kchess-domain/src/time_control.rs`: `STARTS`, `estimated_seconds`, `speed`, `at_least`, `TimeControl::speed`, `parse`
- `crates/kchess-domain/src/time_control.rs`: `each_bound_starts_the_next_speed`, `a_pgn_time_control_has_lichess_s_speed`, `a_huge_time_control_is_classical_not_an_overflow`
- `crates/kchess-readers/src/chesscom.rs`: `speed`
- `crates/kchess-core-gamedb/src/gamedb/scan.rs`
- `crates/kchess-domain/src/records/time_control.rs`: `total_seconds`, `speed_for`,
  `can_board_seek`, `can_direct_challenge`, `can_play_online`
