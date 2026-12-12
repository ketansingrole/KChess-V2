# 0246. The core locks engine help while a Lichess game is on the board, played elsewhere or about to open, and reports each change at once

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The core decides whether engine, review and explorer help is lent (`OnlineSession::assistance`),
and runs a state hook that stops or frees the engines. Several things went wrong when help
followed the game's state late or out of order:
- The busy state of the engines was taken only from the next state report, so reviews stayed
  paused after a game ended.
- Two runs of the state hook could overlap: a run that read whether help was blocked and then
  stalled overwrote a newer run's answer, and lent the engines to reviews in the middle of
  another account's game.
- A check for a game that failed left help locked while the app took it as lent, because the
  change was never reported.
- A game kept as played elsewhere and then opened on the board, if left in that list, would keep
  help locked after its finish on the board alone.
Lichess closes a game's board stream when the game ends, and a game Lichess says started may be
one the Board API cannot play (started on another device).

## Decision
- `begin_game` sets the live and protected game before it returns, so the game counts as played
  at once; its stream runs on a task. It removes the game from `elsewhere`, and moves
  `resume_attempt` on so a recovery check begun before it applies nothing.
- `on_game_event` marks the stream finished when a status says the game is over, so the stream
  is not reconnected, and a game's last event changes the board's game only while it is still
  that game (a replaced game's `gameFull` does not describe the one opened since). The stream's
  end takes the game off the board only when the game finished and the stream is still the
  board's controller (`State::stream_ended`).
- `refresh_assistance` runs as soon as a game stops being live or protected, without the state
  lock held, rather than waiting for the next state report.
- `started_elsewhere` locks help for a real-time game the board cannot play until Lichess says it
  finished (`finished_elsewhere`); a correspondence game does not lock it.
- `open_queued` brings a real-time game of the same account that started while the board was
  busy (`State::queued_game`) to the board once the board's game ends, unless it finished first;
  when it cannot be attached, `ongoing_changed` checks whether it is still played.
- `run_state_hook` holds `state_hook_turn` so runs follow one another, each reading whether help
  is blocked once it is its turn. Every run ends with `report_assistance`, which emits
  `CoreEvent::Assistance` whenever the help lent differs from what frontends were last told.

A real-time game Lichess starts beside the board's game (`Started::ListedOnly`) also goes through
`started_elsewhere` and locks help until it ends, as a game the Board API cannot play does;
otherwise the board's game ending would lend help in the middle of it.

The lock is reported on each change and once: locked while the check runs, still locked when it
fails, lent once a check finds no game (the failed check of the Context is a regression of
2026-11-20).

## Consequences
Every path that ends a live or protected game must call `refresh_assistance` after releasing the
state lock. A new reader of whether help is blocked inside the hook must read it under the turn.
Help is reported only on change, so `assistance_reported` must stay the one record of what was
told.

## Where
- `crates/kchess-core-lichess/src/lichess/online/session/play.rs`: `OnlineSession::begin_game`, `OnlineSession::on_game_event`, `OnlineSession::started_elsewhere`, `OnlineSession::open_queued`, `OnlineSession::refresh_assistance`, `OnlineSession::run_state_hook`, `OnlineSession::report_assistance`, `OnlineSession::assistance`
- `crates/kchess-core-lichess/src/lichess/online/state.rs`: `State::stream_ended`, `State::started_elsewhere`, `State::finished_elsewhere`
- `crates/kchess-core-lichess/src/lichess/online/session.rs`: `OnlineSession::on_event_stream`
- `crates/kchess-core-lichess/tests/lichess/lichess_online.rs`: `each_change_of_the_assistance_lock_is_reported_once`
