# 0351. Every Retry-After the core reads is read by one function, as seconds that may hold a fraction

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The core's three readers of `Retry-After` (downloads, Lichess, Chess.com) each read it
differently: an integer with spaces trimmed, one without, and a fraction. One server's answer
was waited three lengths. Lichess's reader, which the most requests go through, read a fraction.
RFC 9110 also allows an HTTP date, but none of the services the core calls sends one.

## Decision
`retry_after` reads the header as a number of seconds, with spaces around it trimmed and a
fraction allowed ("1.5"). A negative, endless or not-a-number value is none; one too large for
a `Duration` is `Duration::MAX`, for the caller's cap. The date form is not read. Each caller
decides how long it waits at most, and how long when there is no number.

## Consequences
A test in `net.rs` fails when any other source of the core names `RETRY_AFTER` or
`"retry-after"`. A service that starts sending the date form gets the caller's default wait
until `retry_after` reads it.

## Where
- `crates/kchess-core-base/src/net.rs`: `retry_after`
- `crates/kchess-core-base/src/download.rs`: `MAX_RETRY_AFTER`
- `crates/kchess-core-lichess/src/lichess/policy.rs`
- `crates/kchess-core-chesscom/src/chesscom.rs`
