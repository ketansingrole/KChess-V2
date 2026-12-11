# 0061. A loopback stand-in waits for its client to hang up before closing

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
A server that closes its connection first loses its response on some Windows PCs, whose
127.0.0.1 filter turns the close into a reset. The core's own servers already wait
(`kchess_core::loopback::close_after_client`, in `crates/kchess-core-base/src/loopback.rs`).

## Decision
After writing a response, `answered` flushes and reads until the client hangs up, for at most
`HANG_UP_WAIT` (10 s).

## Consequences
A client of the stand-ins must read to the end of the body it was told (sized or chunked) and then
hang up, rather than read to end of stream: the test helper `send` in `tests.rs` does so.

## Where
- `crates/kchess-testkit/src/lib.rs`: `HANG_UP_WAIT`
- `crates/kchess-testkit/src/lib.rs`: `answered`
- `crates/kchess-testkit/src/loopback.rs`: `answered`
- `crates/kchess-testkit/src/tests.rs`: `send`
- `crates/kchess-standin/src/lichess.rs`: `return_from_login`
- `crates/kchess-standin/src/lichess.rs`: `response_complete`
- `crates/kchess-core-lichess/src/lichess/oauth.rs`: `hand_back` (leaves an answered callback
  connection open until the browser hangs up, through `close_after_client`, while the sign-in goes
  on)
