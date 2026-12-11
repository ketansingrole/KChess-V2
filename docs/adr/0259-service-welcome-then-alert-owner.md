# 0259. A new client is sent `welcome`, then the alert owner, then every event

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The window focused last alerts the person, and the core reports the owner only when it changes.
A client that joins while another window keeps focus would otherwise never learn the owner.

## Decision
`welcome` queues `Frame::Welcome` first, then, inside `Core::with_alert_owner` (which holds the
lock alert reports take), the current owner, and registers the client for events before that lock
is let go, so no owner change falls between the two.

## Consequences
Registration for events must stay inside `with_alert_owner`.

## Where
- `crates/kchess-service/src/server.rs`: `welcome`
- `crates/kchess-core/src/core.rs`: `with_alert_owner`
