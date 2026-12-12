# 0693. The online session follows Lichess's streams, drops what an older session sends, and debounces its ongoing-games event

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The online-play session holds the account's event stream (challenges and pairings), the game
stream of the board, the idle lobby stream, the quiet streams that follow every other connected
account's games, seeks and challenge creation, recovery after a restart, and the moves and
actions of the live game. Lichess is the authority on all of it. Streams and replies outlive the
session that opened them: a stream or answer can arrive after the player cancelled or opened
another game. A move or action whose answer is lost may or may not have reached Lichess.

## Decision
- Every state change comes from a Lichess event or reply, never from what KChess expected to
  happen; reconnecting keeps the playing account.
- The session carries an epoch (`State::epoch`) that ending a session moves
  (`OnlineSession::end_session_if`, reached by `cancel`); work notes the epoch it started under,
  and a late stream event or reply from an older session is dropped.
- The core's connection report (`online:state`, `OnlineConnection`) carries that epoch in
  `session`, a whole number as the core counts it. The online game drops a report from an older
  session than the one it follows (`Run::read_connection`). While the board itself asks Lichess for
  a game in progress (`Run::checking`) it writes its own report, with the epoch it holds. `kind` is
  the kind of failure behind the state, so the page offers what can help.
- A move or action is sent once; an ambiguous answer is never replayed (ADR 0110).
- A POST with nothing to send still sends an empty form body (`send_action` with no fields).
- `online:ongoing-changed` (`CoreEvent::OngoingChanged`) is debounced by `ONGOING_DEBOUNCE`
  (750 ms): each change restarts the wait, so a burst is announced once.
- The presence cache keeps only finished answers, for `PRESENCE_TTL` (4 s), at most
  `PRESENCE_MAX` (100) of them, and is cleared when a session ends.

## Consequences
New work in the session must note the epoch it starts under and check it before it reports or
writes. A new mutation must not be retried after an ambiguous answer. A frontend listening to
`online:ongoing-changed` hears about a burst of changes once, up to 750 ms late.

## Where
- `crates/kchess-core-lichess/src/lichess/online.rs`
- `crates/kchess-core-lichess/src/lichess/online/state.rs`: `State`, `ONGOING_DEBOUNCE`, `PRESENCE_TTL`, `PRESENCE_MAX`
- `crates/kchess-core-lichess/src/lichess/online/session.rs`: `OnlineSession::ongoing_changed`
- `crates/kchess-core-lichess/src/lichess/online/session/sessions.rs`: `OnlineSession::end_session_if`
- `crates/kchess-core-lichess/src/lichess/online/session/play.rs`: `OnlineSession::send_action`, `OnlineSession::presence`
- `crates/kchess-domain/src/online_game/connection.rs`: `OnlineConnection`, `OnlineConnection::epoch`
- `crates/kchess-domain/src/online_game/events.rs`: `Run::read_connection`, `Run::checking`
