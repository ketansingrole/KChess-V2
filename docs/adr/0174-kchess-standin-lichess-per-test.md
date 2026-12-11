# 0174. Each test owns its stand-in Lichess, telling sign-ins apart by their login

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The app's end-to-end tests and `cargo xtask bench` point the core at a stand-in Lichess on
127.0.0.1 through its test origin. Tests run side by side in one process, so state one test
leaves in the stand-in must not reach another, and a test that never signs in must not see an
account at all. The stand-in does not depend on the core, so it cannot read the permissions
KChess asks for itself.

The stand-in also copies what Lichess does where the app's tests depend on it:

- A challenge sent on the account's event stream and not yet accepted or declined is listed by
  `GET /api/challenge` and sent again on every event stream that opens. The stream that took one
  may be a watcher the lobby then replaced, which left the challenge to the lobby (Windows
  Stress, 2026-11-27).
- A game started where the Board API cannot play it (`compat.board` false) has a board stream
  that answers 400.
- A login granted before KChess asked for its newer permissions is listed by `/api/token/test`
  with only the first few.
- The account's own studies' `Last-Modified` lies long before this computer's clock.
- A game whose board stream says it is correspondence (three days a move, no clock) keeps a rapid
  listing, so it still comes to the board on its own; a correspondence game on the account's move
  in `account/playing` is left there by the app, which opens one only when it is picked.
- A request the app gave up on can still arrive late, so how many event streams opened says less
  than how many are still read.

## Decision
`Lichess::start` starts an HTTP/1.1 server of the test's own, on its own port, holding everything
it shares between requests in its `Stand`: the sessions, the players' played time, the requests
it had no answer for (`unknown`), and the permissions a login is granted (`every_scope`), which
whoever starts it names from the core's list (`stand_in` in the e2e harness). `Lichess::session`
makes a `Session` per sign-in, keyed by a code counted up in `Stand`; `token` makes the login
`lip_e2e_<code>` from it, and `login` reads the code back. A request that no public page answers
and that carries no known login is dropped unanswered (`serve`), so to a test that does not sign
in Lichess cannot be reached, as if nothing listened. `Session` counts both `streams` and
`listening`, keeps unanswered challenges in `inbox`, and refuses the board stream for
`elsewhere`, as above.

## Consequences
No state lives in a process-wide global: what one sign-in holds belongs in `Session`, what the
whole stand-in holds in `Stand`. A test asserting on open streams reads `listening`, not
`streams`. A new answer for a public page must not need a login, and one for a signed-in page
must go through `signed_in`. Each test pays for a server of its own.

## Where
- `crates/kchess-standin/src/lichess.rs`: `Lichess::start`, `Lichess::session`, `Stand`
- `crates/kchess-standin/src/lichess.rs`: `serve`, `token`, `login`, `signed_in`, `Session`
- `crates/kchess-standin/src/lichess/board.rs`: `event_stream`, `board_stream`, `playing`
- `crates/kchess-standin/src/lichess/account.rs`: `public_accounts`
- `crates/kchess-standin/src/lichess/studies.rs`: `studies_modified`
- `apps/gpui/src/e2e/mod.rs`: `stand_in`, `Harness::signed_in`
