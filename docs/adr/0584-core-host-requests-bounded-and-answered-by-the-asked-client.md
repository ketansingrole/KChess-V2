# 0584. A core's host request is bounded, refused once the core closes, forgotten however its wait ends, and answered only by the client it was sent to

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The core asks its host for things only the host can do (the OS secret store when the profile's
own credentials are not in use, opening the browser, bringing the window forward, power state):
it emits `host:request` (a `HostAsk`) and the host answers with `host.reply(id, reply)` (a
`HostReply`, `Core::host_reply`). A host that never answers must not hang the core. While the
core closes, work it had spawned can still start a host request that no host will ever answer.
A caller can be cancelled while it waits, for example when its window has gone. One shared core
serves several clients, so another client could answer a window's `secrets.decrypt` with a
token of its own.

## Decision
- Every request waits at most `DEADLINE` (30 s); `Capabilities::request_within` takes its own
  bound.
- `Capabilities::close` sets `Requests::closed` and clears the waiting requests under the same
  lock that `Capabilities::request_within` takes to register one, so no request is registered
  after it: later requests fail at once instead of waiting out `DEADLINE`.
- A registered request is removed by a drop guard, so it is forgotten whether it is answered,
  times out or its caller is cancelled, instead of staying until the core closes.
- Each waiting request records the connection it was routed to (`None` when it was emitted to
  every client). `Capabilities::reply` ignores unknown ids and ignores an answer from any
  connection but that one. A reply made outside any connection's scope counts as the asked
  client's: in-process callers run unscoped, while every socket client's call is scoped
  (`Core::call_as`).

## Consequences
A new way to register a host request must check `closed` under the same lock and keep the drop
guard. A socket client's reply must stay scoped to its connection, or it could answer requests
sent to other clients.

## Where
- `crates/kchess-core-base/src/capabilities.rs`: `Capabilities::request_within`,
  `Capabilities::reply`, `Capabilities::close`, `Requests`, `DEADLINE`
