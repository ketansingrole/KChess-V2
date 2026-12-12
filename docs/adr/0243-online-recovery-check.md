# 0243. A check for games in progress takes the board only for a real-time Board API game, and every other real-time game locks engine help

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
After a start, a restart or a lost connection the core asks Lichess what each connected account
plays (`/api/account/playing`). Correspondence games last for days. The Board API cannot play
some games (one started on another device). A finish can go unheard while an account's stream
is down or replaced by another account's. An invalid answer read as "no games" once let a check
settle the games played elsewhere and lend engine help in the middle of one. A 403 for a reason
other than a refused login asked to reconnect, and reconnecting changed nothing.

## Decision
- `resume` checks the protected game's account first. Another account's failure is kept
  (`checking.error`) and the next account tried; the protected account's failure, or a
  cancellation, ends the recovery. Only a refused login (`ErrorKind::Login`, or a login that is
  unavailable) reports `AuthRequired`; other failures report `Disconnected`.
- `check_account` takes the board only for a real-time, board-compatible game; correspondence
  games open only when the player picks one. Every other real-time game, including one the Board
  API cannot play, joins the games played elsewhere and locks engine help until it ends. Accounts
  not checked yet keep the games they were known to play (`found_elsewhere` with `complete`
  false).
- The old session ends as a start does (`cancel_for_start`) while the recovery is still
  unverified, and only once the game is on the board is it marked verified, so help is never lent
  in between.
- When no account plays a board game, `resume_body` records what is played elsewhere and clears
  the unverified flags inside the session end's `commit`, before the end reports the lock, so a
  game a check just found never has help lent meanwhile.
- `ongoing` lists every account's games, records the real-time ones as played elsewhere except
  the board's own (which ends with the board), and lists challenges for accounts without an open
  event stream. An invalid answer is an error, never no games.
- Both then watch every connected account from now on (`watch`), retrying a watcher that gave up
  or was refused, so a game started after the check is seen too.

Every connected account's games are followed, each account by one event stream (`sync_streams`),
so a real-time game started on another connected account (on the website or a phone) locks engine
help at once, not only after the next check of every account, which the correspondence setting
can turn off. Recorded from a regression of 2026-11-24, when only the selected account's event
stream was open.

One task owns each connected account's event stream (`AccountStream`). The board's game
(`controller`) covers its own account; every other account's stream serves either the idle lobby or
a watcher (`Role`), and switches between the two without reopening, so a second stream is never
opened for an account. A stream Lichess refused for good, or one that ended without ever opening,
leaves the account unknown and help locked; one that drops after it opened keeps the account known;
`ongoing` and `watch` start one that gave up.

## Consequences
A change to these checks must keep help locked until every account has answered or is watched,
and must never treat an unreadable answer as an empty one.

A change must not open a second stream for an account, and must not treat an account whose stream
never opened as having no game.

## Where
- `crates/kchess-core-lichess/src/lichess/online/session/sessions.rs`: `OnlineSession::resume`, `OnlineSession::resume_body`, `OnlineSession::resume_account`, `OnlineSession::check_account`, `OnlineSession::ongoing`
- `crates/kchess-core-lichess/src/lichess/online/state.rs`: `State::found_elsewhere`
- `crates/kchess-core-lichess/src/lichess/online/session/watchers.rs`: `OnlineSession::sync_streams`, `Role`, `AccountStream`
- `crates/kchess-core-lichess/tests/lichess/lichess_online.rs`: `a_game_started_on_another_account_locks_help_at_once`
