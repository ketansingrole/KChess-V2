# 0734. UCI lifecycle tests wait for the engine's handshake with the core's own deadline

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The handshake deadline counts the process's start too. A loaded Windows runner took over 2 s to
start the fake engine (CI 2026-11-18), past the 2 s these tests once used. None of the lifecycle
tests is about the deadline.

## Decision
Tests for an engine that answers use `DEFAULT_DEADLINE` as their handshake deadline.

## Consequences
A test that is about the deadline sets its own. An engine that closes its output but keeps running
must fail a search and have its process killed, not leave an infinite search waiting forever
(2026-11-15: it held the engine from every review).

## Where
- `crates/kchess-core-engine/tests/engine/uci_lifecycle.rs`: `HANDSHAKE`,
  `fails_a_search_whose_engine_closes_its_output_and_keeps_running`
