# 0498. The Lichess sign-in answers only its own callback, once, on a bounded loopback server

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess signs KChess in with OAuth (client id `kchess-desktop`) and PKCE: the verifier, 32 random
bytes in unpadded base64url, stays in the core, and only its SHA-256 (`S256`) goes to Lichess. The
browser comes back to a server KChess runs on 127.0.0.1, and anything on the machine can reach that
port: the browser itself asks for a favicon, port scanners probe it, and another program could
send a forged callback. A connection may also connect and send nothing.

## Decision
- `new_state` makes 24 random bytes of state per sign-in; the callback must carry it, compared in
  time that depends only on the lengths (`same_secret_in_constant_time`).
- `wait_for_redirect` ends a sign-in only on a request for its own `path` (`/callback` for
  Lichess) with that state. Any other request gets a 404 and does not end it; the first matching
  one ends it, so the server answers it once.
- Each connection's request head is read on its own task, so a silent connection cannot hold the
  browser's callback up behind it. At most `PENDING_HEADS` (16) heads are read at once; a head
  must arrive within `HEAD_TIMEOUT` (5 s) and is read up to `HEAD_LIMIT` (8192 bytes). The tasks
  are dropped, and aborted, when the wait returns.
- The browser has `CALLBACK_TIMEOUT` (300 s) to come back before the sign-in fails with
  "Lichess login timed out."
- `on_return` runs as soon as the matching callback arrives, before the token exchange.
- The page the browser lands on is served `no-store`, `no-referrer` and under a CSP that allows
  inline styles only (`page_response`).

## Consequences
A change to the callback server must keep a stray, forged or silent connection from ending or
stalling a sign-in, and keep the state check constant-time. A seventeenth connection waits for a
pending head to end, at most `HEAD_TIMEOUT`. The same server serves the ChatGPT sign-in through
`wait_for_redirect`.

The end-to-end sign-in test checks the page the browser lands on by its text ("Signed in to
Lichess"), never by the absence of script: a filtering proxy on the PC (AdGuard for Windows) adds
its own scripts to the page on the way, so the served page can carry script that KChess did not
write. That the page KChess writes carries no script is held by a unit test of `callback_page`
itself (`the_pages_the_browser_shows_carry_no_script`).

## Where
- `crates/kchess-core-lichess/src/lichess/oauth.rs`: `OAUTH_CLIENT_ID`, `CALLBACK_TIMEOUT`, `HEAD_TIMEOUT`, `HEAD_LIMIT`, `PENDING_HEADS`, `new_pkce`, `new_state`, `wait_for_redirect`, `same_secret_in_constant_time`, `page_response`
- `crates/kchess-core/src/facade/ai.rs`: `ai_sign_in`
- `crates/kchess-core-lichess/tests/lichess/lichess_oauth.rs`: `a_login_completes_through_the_loopback_callback`
- `crates/kchess-core-lichess/src/lichess/oauth/page.rs`: `callback_page`, test
  `the_pages_the_browser_shows_carry_no_script`
