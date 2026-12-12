# 0318. A frontend's core handle queues calls at once, reconnects with a growing wait and reports focus again

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A frontend holds its core through one `CoreHandle`, whether the core is the profile's shared
service or one served in its own process over a pipe (`docs/shared-core.md`). The core starts
calls in the order they were made, so a stop made before a start stops what came before it and
two writes land in order, but only if each call is sent when it is made, not when its future is
first polled. The shared core can stop; the core reads which window is focused to choose the one
that raises system notifications, and a new connection knows nothing of the old one's focus. A
host request the core sends carries its own deadline in the core.
A core in the frontend's own process (`Mode::Embedded`) is opened by `kchess_service::embed`,
which the app's tests and benchmark and the command line hand `CoreHandle::open` as
`Options::embed`, and is served by the shared service's own connection handler
(`server::handle`) over an in-process `tokio::io::duplex` pipe of `PIPE` (256 KiB): the same
frames, checks, connection ids, event routing and cancellation as the socket, so a frontend and
every test of one run the path people run (`docs/shared-core.md`). Calls on an embedded core
take effect in the order they were made, though each runs on whichever worker takes it.

## Decision
`CoreHandle::call` and `CoreHandle::request` send the call before returning the future. With
`Options::reconnect`, the pump reconnects when the shared core stops, waiting `RESTART_FIRST`
(200 ms) and doubling up to `RESTART_LIMIT` (5 s), until it connects or the handle is gone or
closed, and reports `ClientEvent::Reconnected`; otherwise `ClientEvent::Closed` ends the events.
The handle keeps the last focus it was told (unknown, blurred or focused) and sends it on each new
connection. A host request answered through `Options::answer` is replied to and the reply's
failure ignored: a reply that does not arrive fails the request at the core's deadline.

The app opens its core with `reconnect: true`, so a shared core that stops is started again, and
the app's users start again what they had started there on `ClientEvent::Reconnected`.

## Consequences
Anything wrapping `CoreHandle::call` must not defer the send into its future. A new piece of
per-connection state the core needs (like focus) must be resent in `Restart::reconnect`. A
reconnect that finds the handle closed meanwhile drops the new connection.

## Where
- `crates/kchess-client/src/handle.rs`: `CoreHandle::call`, `CoreHandle::request`,
  `CoreHandle::focus`, `Restart::reconnect`, `RESTART_FIRST`, `RESTART_LIMIT`, `deliver`, `pump`
- `crates/kchess-core-base/src/capabilities.rs`: `Capabilities::request_within`, `DEADLINE`
- `apps/gpui/src/core.rs`: `open`
- `crates/kchess-service/src/embedded.rs`: `embed`, `InProcess`, `PIPE`,
  `calls_take_effect_in_the_order_they_were_made`
