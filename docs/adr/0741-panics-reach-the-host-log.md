# 0741. Panics are sent to the host's log through a weak, try-locked host

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
A panic is caught around each core call (`caught_as`, [0175](0175-core-calls-take-turns.md)) or by
tokio when a task panics ([0273](0273-spawned-panics-end-as-failures.md)), so the process survives.
Without a hook its message would go only to stderr, which a packaged app does not keep. The hook
can run while the host is being replaced, and a blocking read of the host slot there would
deadlock.

## Decision
`report_to`, called as a core opens (`Core::opened`), installs, once, a panic hook that logs the
message to the host of the core opened last and then calls the previous hook (stderr). An app whose
core is the profile's service logs its own panics
([0624](0624-crashes-leave-a-line-in-the-log.md)). The host is held weak so a closed core's host is
not kept alive, and the hook reads it with `try_read`, dropping the report instead of waiting.

## Consequences
The hook must never block on the host slot. A panic during a host swap may go unlogged to the host,
but still reaches stderr.

## Where
- `crates/kchess-core-base/src/panics.rs`: `report_to`, `report`
- `crates/kchess-core/src/core.rs`: `Core::opened`
- `crates/kchess-host/src/lib.rs`: `panic_message`
