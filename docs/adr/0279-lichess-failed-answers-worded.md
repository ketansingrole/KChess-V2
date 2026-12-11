# 0279. A failed Lichess answer reaches people as a worded error of a kind, and its technical form only the log

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Lichess answers failures with a status and a body that may be JSON, plain text or a website
page (its 404 page among them). Showing the status, the endpoint or the raw body tells a player
nothing and can put a whole web page in the interface. Lichess's 403 covers both a request it
refuses and a login that lacks a scope or was revoked; only the body tells them apart.

## Decision
- Every failed answer becomes a `LichessError` (status, endpoint, detail) and from it a
  `CoreError` with an `ErrorKind` (`LichessError::kind`): 401, or a 403 whose body mentions a
  scope, token, OAuth or permission (`LichessError::mentions_login`), is a login failure; other
  400, 403, 409 and 422 are refusals; 404 and 410 not found; 429 rate limited; anything else
  unavailable.
- `LichessError::message` is what a person reads: Lichess's own reason (`LichessError::reason`)
  when its `error` or `message` text is one plain sentence of at most 160 characters, otherwise
  the kind's sentence. It never holds the status, the endpoint or the raw body.
- `LichessError::technical` holds those, and `Request::failed` sends it to the log.

## Consequences
A new reader turns a failed answer into an error through `Request::refused` or `Request::failed`,
never by formatting the response itself. A new kind of failure gets its own sentence in
`LichessError::message`.

## Where
- `crates/kchess-core-lichess/src/lichess/client.rs`: `LichessError`, `LichessError::kind`, `LichessError::message`, `LichessError::technical`, `LichessError::reason`, `LichessError::mentions_login`, `Request::failed`, `Request::refused`
- `crates/kchess-readers/src/lichess.rs`: `error_detail`
