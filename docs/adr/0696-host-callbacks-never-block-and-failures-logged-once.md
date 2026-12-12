# 0696. The core's host callbacks never block, and a service's failures reach the log once through `logged`

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The core calls its `Host` (`log`, `emit`, `emit_to`) from its worker threads. A callback that
waited on the frontend, a lock the frontend holds or a slow sink would stall the work that
called it. Events for one client only (an analysis's updates, a watch's frames, a host request)
go to that connection; a host serving a single client has nowhere else to send them. The game
databases and the puzzles each wrote their own failure logging, the same but for their words,
so a failure could be logged in two shapes, or twice.

## Decision
A `Host`'s callbacks must not block. `emit_to` sends to one connection; its default delivers
the event like any other, which is right for a host with one client. A service's calls pass
their answers through `logged`, which logs a failure once as a warning under the service's
scope ("Game database import failed …") by `log_failure`; the person is told the error's
message by whoever called, while the log keeps which call it was. A service's own `logged`
only names its scope and calls this one; `failures_are_logged_only_through_logged` fails if
another file words a failure the same way.

## Consequences
A host that has to do slow work for an event queues it and returns. A new service logs its
failures by passing results through `logged`, not by formatting its own warning.

## Where
- `crates/kchess-core-base/src/host.rs`: `Host`, `Host::emit_to`, `log_failure`, `logged`,
  `failures_are_logged_only_through_logged`
- `crates/kchess-core-gamedb/src/gamedb/mod.rs`: `logged`
- `crates/kchess-core/src/puzzles/mod.rs`: `logged`
