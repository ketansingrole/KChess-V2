# 0609. Lichess stream bodies are read in bounded lines, without panics, releasing the connection on every exit

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Lichess's NDJSON streams (events, a game's board stream, seeks, TV, exports) are outside input:
their bytes arrive in chunks that split lines anywhere, blank lines are keep-alives, and nothing
bounds how long a line may grow. A reader that indexes into such bytes can panic on a short or
odd chunk, and one that buffers without a limit can be made to hold any amount of memory. A read
that is cancelled or fails part way must not keep the connection open. The app this core
replaced decoded stream text with `TextDecoder`, which turns invalid UTF-8 into U+FFFD rather
than failing.

## Decision
- `stream.rs` denies `clippy::indexing_slicing` outside tests, so no index into a body can panic.
- `read_lines` reassembles lines across chunks and refuses a line longer than
  `LineOptions::max_line_bytes` (`MAX_LINE_BYTES`, 2,000,000 bytes by default), measured from the
  line's first byte; an unfinished line longer than the limit is refused before its newline
  arrives.
- Each line is decoded as UTF-8 with invalid bytes becoming U+FFFD (`emit`), as `TextDecoder`
  does, trimmed, and skipped when blank unless `heartbeats` asks for it.
- `on_line` may fail: the read stops at that line, so a malformed record surfaces when it
  arrives, not when the stream ends.
- `read_lines` and `read_chunks` own the body and drop it on every exit, so a cancelled, stalled
  or failed read releases the connection. Cancellation answers with an abort error; a broken
  connection with `THE_CONNECTION_TO_LICHESS_DROPPED` (`ErrorKind::Offline`).

## Consequences
A change to the readers must keep them free of panicking indexing, bounded in what they buffer,
and owning the body. Lowering the line limit must leave room for the largest record Lichess
sends; `rejects_an_oversized_line_measured_from_its_start` holds the bound.

## Where
- `crates/kchess-core-lichess/src/lichess/stream.rs`: `MAX_LINE_BYTES`, `LineOptions`,
  `read_lines`, `read_chunks`, `emit`, `connection_dropped`,
  `tests::rejects_an_oversized_line_measured_from_its_start`
