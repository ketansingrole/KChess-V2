# 0056. A Chess.com game's speed comes from its time control, with Chess.com's class for daily games and unreadable controls

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Chess.com writes a day-a-move control as `1/86400`. A control KChess could not read was zero seconds, so every such game was UltraBullet.

## Decision
`speed` uses Lichess's estimate of the time control (`kchess_domain::time_control::speed_of`), except that Chess.com's `time_class` has the last word on a daily game and names the speed of a control KChess cannot read; failing both, classical.

## Consequences
An unreadable control must not fall through to a zero-second estimate.

## Where
- `crates/kchess-readers/src/chesscom.rs`: `speed`
- `crates/kchess-readers/src/chesscom.rs`: `an_unreadable_control_takes_chess_com_s_class`
