# 0132. A game connection lost for good is put to the player in one dialog per loss

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A game connection gone for good (lost, taken by another device, its login refused) stops play
until the player acts. A connection reconnecting on its own comes and goes with each try. On
launch the game's page opening and the loss arrive in either order, and the event stream can
announce a game whose board stream already failed for good, after which the core opens no new
stream. A correspondence game, played without a live connection, reads as disconnected with
nothing lost. Only a failure that ended the stream carries an error kind, and the event stream's
own states must not clear the game's failure.

Lichess keeps one stream per player and game: opening it on another device closes this one.
Reconnecting would only take it back, and the two devices would trade it about once a second.

## Decision
A lost game connection is noted (`lost`) and asked about in a dialog once the game's page shows
it (`connection_lost`), once per loss (`alerted`, cleared when the connection comes back).
Reconnecting is told only in the game's panel. The failed state is kept (`failed_state`) and
replayed when a game start for the same game arrives after it. `failure` is set from the game
lane's reports, and only raised, never cleared, by the event lane's.

In the core, a game stream that Lichess closes cleanly within `SUPERSEDED_WITHIN` (ten seconds)
of opening, with the game still on, `SUPERSEDED_TIMES` (two) times in a row, is taken to be
played on another device: it is not reopened, and the loss is reported as `PLAYED_ELSEWHERE`.
Play on Lichess asks about a loss that came before the page once the shell has shown the page (`window.defer(cx, game::connection_lost)` in its `PageView::shown`).

Under the lost connection's notice in the game's panel (`OnlinePage::connection_actions`), and in
the dialog (`connection_lost`), Reconnect is offered only for a connection that may come back:
`Failure::Interrupted`, `Failure::Checking` and `Failure::Elsewhere` (reconnecting a game taken
by another device takes it back here). A refused login (`Failure::Login`) is fixed in Account
settings, and a game Lichess refused or no longer has (`Failure::Refused`, from `ErrorKind::Refused`
or `ErrorKind::NotFound`) can only be watched.

A lost connection is told in the game's panel and the players' lines, never above or below the
board, so the board never moves for it.

## Consequences
Only a loss the core reported is asked about. A change to the reports' order on launch must keep
the failure standing.

## Where
- `crates/kchess-page-online/src/state/mod.rs`: `OnlineState::alert_if_lost`, `OnlineState::mark_alerted`, `OnlineState::receive`
- `crates/kchess-page-online/src/game/connection.rs`: `connection_lost`,
  `OnlinePage::connection_actions`, `Failure`, `connection_failure`
- `crates/kchess-core-lichess/src/lichess/online/state.rs`: `SUPERSEDED_WITHIN`, `SUPERSEDED_TIMES`, `PLAYED_ELSEWHERE`
- `crates/kchess-core-lichess/src/lichess/online/session.rs`: `OnlineSession::listen_loop`
- `crates/kchess-page-online/src/lib.rs`: `PageView for OnlinePage`, `shown`
- `crates/kchess-page-online/src/game/panel.rs`: `OnlinePage::game_view`, `end_banner`
