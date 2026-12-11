# 0244. Ending an online session is one step under the state lock, and withdraws its own challenge by id

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A session ends when the player cancels, when another game is opened, when a seek or challenge
starts, and when a recovery check finds a game or finds none. A recovery check runs across
awaits, so a game can take the board (a seek's, announced by its event stream) between the check's
last answer and the end it applies. A challenge the ended session sent may already have been
accepted, with the stream that would say so ended along with the session. A session started
meanwhile sends its own challenge, with another id. When a seek or challenge starts, a check for
a game in progress that has not answered yet would, if reported as a game to reconnect to,
replace the seek the player just started; the seek's own event stream announces any game in
progress anyway.

On 2026-11-15 the withdrawal of a challenge ended by Cancel waited on the session staying the
same, so a seek started before that withdrawal ran left the challenge open on Lichess to be
accepted.

## Decision
- `end_session_if` runs its `commit` first, under the same lock as the end: a recovery applies
  what it found and checks that no game took the board meanwhile in one step, or ends nothing.
- The ended session's pending challenge counts as a game started elsewhere
  (`started_elsewhere`) until Lichess confirms the withdrawal, and is withdrawn by its own id
  (`cancel_challenge`), whatever session has started since.
- The accounts the ended streams covered are watched (`sync_streams`) until a new stream covers
  them. With nothing left to report, engine help is refreshed, since the live game is gone.
- `cancel_for_start` ends the session without reporting an unanswered check as a game to
  reconnect to; engine help stays blocked until a check answers (`assistance_blocked`).
  `cancel_inner` reports it. `cancel` also starts the idle lobby stream afterwards
  (`schedule_lobby`), so challenges keep arriving.

`cancel_challenge` sends the withdrawal again when its answer is lost (`RETRY` on transient
errors), since a withdrawal never sent leaves the challenge open to be accepted. Lichess aborts the
game of a challenge accepted meanwhile before either side moves, so a withdrawn challenge never
becomes a game. When Lichess says the challenge is no longer open, it is read
(`/api/challenge/{id}/show`): accepted, its game is on until it finishes and stays counted as played
elsewhere; otherwise it is finished. When neither settles it, the next check of the accounts does
(`ongoing_changed`).

## Consequences
A change that ends a session must go through `end_session_if`, and a decision taken on state
read before an await must be checked again inside `commit`. A pending challenge must never be
withdrawn by "the current challenge", only by the id the ended session held.

## Where
- `crates/kchess-core-lichess/src/lichess/online/session/sessions.rs`: `OnlineSession::end_session_if`, `OnlineSession::cancel_for_start`, `OnlineSession::cancel_inner`, `OnlineSession::cancel`
- `crates/kchess-core-lichess/src/lichess/online/session/start.rs`: `OnlineSession::cancel_challenge`
- `crates/kchess-core-lichess/tests/lichess/lichess_online.rs`: `a_seek_started_right_after_cancel_still_withdraws_the_challenge`
