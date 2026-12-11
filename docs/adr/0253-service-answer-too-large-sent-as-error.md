# 0253. An answer too large for a frame is sent as an error and the connection lasts

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A frame is limited to `MAX_FRAME` bytes. An answer once went over it (every study of a big
account), the write failed, and the connection ended, and with it every answer and event after.

## Decision
`send` writes a `Frame::Result` that `write_frame` refuses with `InvalidData` again as an error
answer for the same call id ("The answer was too large to send."). This relies on `write_frame`
refusing a frame before writing any byte of it: it serializes and checks the length first.

## Consequences
`write_frame` must keep raising `InvalidData` only before anything is written; otherwise a
second frame would follow a partial one and corrupt the stream.

## Where
- `crates/kchess-service/src/server.rs`: `send`
- `crates/kchess-client/src/protocol.rs`: `write_frame`
