# 0174. The stand-in Lichess is one server per process, telling tests apart by their login

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The app's end-to-end tests and `cargo xtask bench` point the core at a stand-in Lichess on
127.0.0.1 through its test origin. Tests run side by side in one process, so they cannot each own
the server, and a test that never signs in must not see another test's account. The stand-in
does not depend on the core, so it cannot read the permissions KChess asks for itself.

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
`server` starts one HTTP/1.1 server for the process. `session` makes a `Session` per signed-in
test, keyed by the code its sign-in returns with; `token` makes the login `lip_e2e_<code>` from
it, and `login` reads the code back. A request that no public page answers and that carries no
known login is dropped unanswered (`serve`), so to a test that does not sign in Lichess cannot be
reached, as if nothing listened. Whoever uses the stand-in names the core's permissions once,
before signing in, through `grant_every_scope`. `Session` counts both `streams` and `listening`,
keeps unanswered challenges in `inbox`, and refuses the board stream for `elsewhere`, as above.

## Consequences
Every per-test state belongs in `Session`, never in a global the server shares, except what is
deliberately shared across tests (`play`'s played time, `unknown`'s requests). A test asserting
on open streams reads `listening`, not `streams`. A new answer for a public page must not need a
login, and one for a signed-in page must go through `signed_in`. The e2e harness must call
`grant_every_scope` before a sign-in that checks the login's permissions.

## Where
- `crates/kchess-standin/src/lichess.rs`: `server`, `session`, `serve`, `token`, `login`
- `crates/kchess-standin/src/lichess.rs`: `Session`, `grant_every_scope`
- `crates/kchess-standin/src/lichess/board.rs`: `event_stream`, `board_stream`
- `crates/kchess-standin/src/lichess/account.rs`
- `crates/kchess-standin/src/lichess/studies.rs`: `studies_modified`
- `apps/gpui/src/e2e/mod.rs`: `Harness::signed_in`
