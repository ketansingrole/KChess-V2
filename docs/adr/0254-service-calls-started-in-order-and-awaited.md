# 0254. A client's calls start in the order sent and are awaited when it leaves

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A spawned task starts whenever a worker picks it up, so a cancel sent after a call could arrive
before the call began and stop nothing. Another worker can finish a quick call before `spawn`
returns. An abort lands only at a call's next await, so a call running on another worker during
disconnect could start this connection's analysis or a watch after `disconnect` forgot the
connection, and nothing would ever stop that engine.

## Decision
`Calls::start` starts the core call with `kchess_core::tasks::started` on the reading task, in the
client's order, and holds the `running` lock across `spawn` until the call is registered, so the
call's own removal always finds its entry (otherwise the entry and its finished task would stay
until the window closes). A reused id stops the earlier call. Stopped calls are kept until the
connection ends, and `stop_calls` aborts every running and stopped call and awaits them all
before `disconnect`; each ends at its next await, so the wait is short.

## Consequences
The core call must be started before it is spawned, and disconnect must follow the wait.

## Where
- `crates/kchess-service/src/server.rs`: `Calls`, `stop_calls`, `serve_client`
