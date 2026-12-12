# 0320. A client sends each call as it is made, cancels one dropped unanswered, and fails every waiting call when its connection closes

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A call used to be sent only once its future was first polled, on whatever worker picked it up, so
a stop made before a start could reach the core after it. A bounded queue would also let a cancel
or a focus change be lost when it is full. A call dropped before its answer must stop the core's
work, not only the reply. Once the connection closes, no reader is left to answer, so a call that
waited would wait forever. A Unix socket sees the client's shutdown at once, but a Windows named
pipe has no half-close and closes only when the reader lets go too. After the handshake, the core
and client share one protocol, so every event name is known and every payload has its event's
shape.

## Decision
`Client::call` takes its place in `pending` and queues its frame before it returns the future, on
an unbounded queue, so calls reach the core in the order they were made and a cancel or focus
change is never dropped. `Unanswered` removes a call dropped before its answer from `pending` and,
once it was sent, queues `cancel`. `pending` becomes `None` when the connection closes (`close`),
under the same lock that admits calls, so a call racing the close fails at once with "The KChess
core stopped." `write_frames` ends when every handle is dropped or a write fails, shuts the
writer down, and drops `writer_done`, which ends `read_frames` too: the connection closes only
once both halves are gone. `read_frames` hands each answer to its waiting call and each event to
the events channel, ignoring a frame it cannot read as an event, then sends `ClientEvent::Closed`.
A frontend that reconnects reports `ClientEvent::Reconnected`: what it had started on the old
connection ended with it.

## Consequences
Anything that must keep its place relative to other calls has to be queued synchronously in
`call`, before the future is returned; the queue is unbounded, so a client that floods calls holds
them in memory. The reader must stop when the writer ends, or a Windows pipe never closes.
Pages that started work on a connection must start it again on `Reconnected`.

## Where
- `crates/kchess-client/src/client.rs`: `Client::call`, `Client::over`, `Unanswered`, `Pending`, `close`, `write_frames`, `read_frames`, `calls_reach_the_core_in_the_order_they_were_made`
- `crates/kchess-client/src/handle.rs`
- `crates/kchess-page-analysis/src/follow.rs`: `AnalysisPage::follow_app` (a search on the lost
  connection ended with it, so `ClientEvent::Reconnected` starts the board's search again with
  `analyse`)
