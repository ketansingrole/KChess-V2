# 0102. A Lichess request uses a stored login when it helps, falls back to anonymous when refused, and never makes signing out wait

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Lichess answers some requests better with a login: an account's own games include private ones,
some public lookups answer only to a signed-in app, and a game export is sent faster. A stored
login can be missing, unreadable (a corrupt OS keychain) or refused by Lichess, and Lichess also
answers 403 for reasons that are not about the login ("not your study", a closed tournament),
which reconnecting does not change. Revoking a login on Lichess can hang or fail.

## Decision
- `as_owner` runs a request with the account's own login, and when the login is missing,
  unreadable or refused it asks again anonymously, so a sync is never worse than an anonymous one.
  `as_owner_downgraded` reports that fallback, and the game sync then does not advance its
  cursor on partial data; an unreadable keychain is logged by `stored_login` and marked
  downgraded rather than silently giving a partial sync.
- `as_any_account` uses a connected login, preferring the account asked about, for public
  lookups that answer only to a signed-in app and for `export_pgn`, which Lichess sends faster
  to a login; a refused login falls back to asking anonymously. A broadcast's games are
  downloaded as PGN (with clocks and comments) through `as_any_account`, so a connected account
  sees the private rounds it may see. The download is asked again anonymously only when Lichess
  refuses the login, which it does before any game has been handed to `on_text`, so no game is
  handed on twice.
- `as_account` answers `Reply::NeedsReconnect` only when the login is missing or unreadable, or
  the error is of kind `Login`. Any other 403 is passed on as the error it is: asking to
  reconnect for it changed nothing.
- `revoke_logins` revokes each login on Lichess (`DELETE /api/token`) before it is deleted here,
  giving each account `REVOKE_TIMEOUT`; a refusal, a missing login or no connection is logged and
  passed over, so signing out never waits on Lichess.

A tracked player (an account with no login, `AccountRow::connected` false) has only public
games, so a sync of it that ran anonymously is whole and moves its cursor; holding it back
re-downloaded the player's full history every sync.

## Consequences
A new Lichess call picks the helper that matches what it needs. Only an error of kind `Login`
may ask a player to reconnect. A sync that fell back to anonymous must not move its cursor.

## Where
- `crates/kchess-core-lichess/src/lichess/accounts/mod.rs`: `Lichess::as_owner`, `Lichess::as_owner_downgraded`, `Lichess::owner_or_anonymous`, `Lichess::as_any_account`, `Lichess::as_account`, `Lichess::revoke_logins`, `Lichess::export_pgn`
- `crates/kchess-core-lichess/src/lichess/accounts/sync.rs`: `Lichess::run_sync`
- `crates/kchess-core-lichess/src/lichess/watch/organise.rs`: `broadcast_games`
- `crates/kchess-core-lichess/src/lichess/tournaments/list.rs`: `team_problem`, which words a
  team's failed events as `login` only for an error of kind `Login`
