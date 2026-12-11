# 0343. Shared-core frames are length-prefixed JSON within fixed limits, and a failure crosses as its words

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Clients and the shared core exchange frames over a local socket or pipe: a 4-byte big-endian
length, then that many bytes of UTF-8 JSON (`docs/shared-core.md`, "Frames"). The reader
allocates the body from the length it was sent, so an unbounded length lets any peer make the
service allocate what it asks. The `hello` frame is read before the token in it is checked, so
the peer sending it has not proven itself yet. Library documents, the largest answers, are
bounded far below 16 MiB. A `CoreError` carries a `source` that lives only in the core's process
and cannot be sent.

## Decision
- No frame is larger than `MAX_FRAME` (16 MiB); `read_frame_within` refuses a longer length
  before allocating, and `write_frame` refuses a longer body before writing.
- The service reads `hello` with `MAX_HELLO` (64 KiB), so an unproven client can make it
  allocate no more than that.
- `write_frame` serializes the body, checks it, and sends the length prefix and the body in one
  write.
- A call's answer is `Answer`: a value (`null` included), or a failure as its message, its
  `ErrorKind` (so the client chooses its action without reading the message), whether it was a
  cancellation (`CoreError::aborted`, which a page that has asked for something since ignores),
  and its `detail`, which the client's log keeps and a person is never shown. The error behind
  it (`CoreError::source`) stays in the core's process; `Answer::into_result` rebuilds a
  `CoreError` without one.
- In `refuse`, `sole` means no other client was connected, so the service is closing and the
  client may start its own release's core.

## Consequences
Raising either limit raises what an untrusted or confused peer can make the service allocate.
An answer over `MAX_FRAME` is not sent as itself (see the record on answers too large for a
frame). A client that needs the cause of a failure reads `detail`, never a source chain.

## Where
- `crates/kchess-client/src/protocol.rs`: `MAX_FRAME`, `MAX_HELLO`, `read_frame_within`,
  `write_frame`, `Answer`, `Frame::Refuse`
- `crates/kchess-service/src/server.rs`: the `hello` read
