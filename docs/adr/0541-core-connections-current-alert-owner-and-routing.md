# 0541. A call carries its connection in a task-local; one window owns alerts and host requests go to a client that declared the capability

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
One core serves several clients (`docs/shared-core.md`): an app that embeds the core is
connection `APP`, and the shared core service adds one connection per socket. Services that hold
one caller's activity (analysis, watching, voice) need to know whose it is, and threading a
connection id through every call would touch every method. Some writes are made by no client's
call (a background job's), and every window must read those again. With several windows, each
would raise its own system notification. A host request (opening the browser, sealing a login,
reading focus) can only be answered by a client that has that capability: the CLI has no window
and opens no browser for another client's sign-in.

## Decision
- A call runs inside `scope`, which sets its connection in the task-local `CURRENT`; `current`
  reads it, and `current_or_app` falls back to `APP` for calls made outside any connection.
  Tasks spawned from a call do not inherit it, so `current` is `None` in background work.
- Writes no client made carry the origin `NOBODY` (`u64::MAX`), which matches no connection, so
  every window reads them again.
- `Connections::alert_owner` is the client with `Capability::Focus` that reported focus last,
  else the one that connected last; one clock orders both, and a client that never focused (or
  lost focus) counts as 0. Clients without windows (a CLI, an MCP server) never alert.
- `Connections::route` sends a host request to the calling client when it declared the
  capability, else to the alert owner when it did, else to any client that did, else nowhere.
- `APP` stays for the embedding app's lifetime; `Connections::without_app` removes it when the
  service serves its own clients.

## Consequences
A service that keeps per-caller state reads `current_or_app` on the call's own task, not in a
task it spawned. `NOBODY` must never be handed out as a connection id. A new host capability is
routed only to clients that declare it, so a client that can answer must say so in its
`ClientInfo`.

## Where
- `crates/kchess-core-base/src/connection.rs`: `APP`, `NOBODY`, `Connections::alert_owner`,
  `Connections::route`, `Connections::without_app`, `scope`, `current`, `current_or_app`
- `crates/kchess-core-store/src/store/mod.rs`: `Database::announce`
