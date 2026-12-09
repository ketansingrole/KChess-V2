# 0063. A stand-in's NDJSON stream checks for a hung-up client before each line

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The client does not send on a stream, so a read that ends means it has gone. A client that hangs
up with lines still unread resets the connection, which Windows always reads as an error, not as
the end of the stream. The stream used to end only at its next keep-alive (5 s for the stand-in
Lichess), and meanwhile took the event a test queued next and sent it to nobody, so the app's newer
stream never had it (`a_challenge_is_answered_from_the_menu`, Windows Stress, 2026-12-03).

## Decision
`ndjson_stream` peeks with a 1 ms read timeout before each line: end of stream or any error other
than a timeout ends the stream; only a read that timed out means the client still listens.

## Consequences
A change must not take a queued line from `next` after the client has gone; the test
`a_stream_the_client_reset_ends_without_taking_a_line` holds this.

## Where
- `crates/kchess-testkit/src/lib.rs`: `ndjson_stream`
- `crates/kchess-testkit/src/tests.rs`: `a_stream_the_client_reset_ends_without_taking_a_line`
