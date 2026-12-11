# 0266. A real-time game holds the online board; a correspondence game gives way to one

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Lichess reports every game an account starts (`gameStart`), real-time and correspondence alike,
and a real-time game's clock runs whether or not it is on the board. One board shows one game at
a time. A real-time seek may stream while a correspondence game is on the board, and a stream
that reconnects reports the same game start again.

An arena pairs the next game as soon as the last one ends, and with the event stream down
meanwhile the new game's start can arrive before the last game's end does (found 2026-12-03 by
`simulation::tournaments`, see 0330). That is why a real-time game started beside the board's game
is queued (`State::queued_game`) rather than dropped.

## Decision
- A started game already on the board changes nothing (`Started::OnBoard`). A correspondence
  game, or any game while a real-time one holds the board, is only listed
  (`Started::ListedOnly`), a correspondence game being opened when asked for. Otherwise it opens
  (`Started::Opens`).
- A real-time game of the board's account that starts while the board's game is still on is
  queued (`State::queued_game`) and opens once that one ends (`OnlineSession::open_queued`),
  unless it finished first.
- While a real-time seek streams from a correspondence game, the seek holds `game_controller`
  and the correspondence game stays on the board (`State::live`), playable.
- A game's start is announced once: the games announced (`State::announced`, the last
  `ANNOUNCED_MAX`) are not announced again after a reconnect.

A start is refused while a real-time game is on the board or protected, but a correspondence game
on the board may be left for a real-time one (`OnlineSession::start`).

## Consequences
Nothing may replace a real-time game on the board while it lasts. A change to how a game opens
must go through `State::started` so the three cases stay one rule.

## Where
- `crates/kchess-core-lichess/src/lichess/online/state.rs`: `State::started`, `Started`, `State::realtime_live`, `LiveGame`, `State::live`, `State::queued_game`, `State::announced`
- `crates/kchess-core-lichess/src/lichess/online/session.rs`: `OnlineSession::on_event_stream`, `OnlineSession::announce`
- `crates/kchess-core-lichess/src/lichess/online/session/play.rs`: `OnlineSession::open_queued`
- `crates/kchess-core-lichess/src/lichess/online/session/start.rs`: `OnlineSession::start`
