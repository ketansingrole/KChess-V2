# 0272. Runs of one key are joined, and bookkeeping around an await is undone on drop

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A call's future can be dropped at any `.await`: a socket client that cancels a call or
disconnects aborts its task, and the code after the `.await` never runs. `SingleFlight` once
left a cancelled run's entry behind, and every later run of its key joined it and failed at
once. Two callers that each looked up a key and found no run going once both started one.

## Decision
Bookkeeping a call adds before an `.await` and must undo after it is undone by a guard
(`OnDrop`, made by `on_drop`) that runs on every path, the drop included. `SingleFlight::run`
looks a key up and adds its run under one lock, so a second caller joins the first and answers
with its result, or with `cancelled` when that run was dropped before it answered. The run's
entry is removed by such a guard however the run ends, and only if it is still that run's
(a generation number tells them apart): `forget` lets the next run of a key start afresh while
the run going still answers those waiting on it.

## Consequences
Code that must undo something after an `.await` holds an `OnDrop` across it rather than writing
the undo after it. A `SingleFlight` result is `Clone`, since every joined caller gets a copy.

## Where
- `crates/kchess-core-base/src/tasks.rs`: `OnDrop`, `on_drop`, `SingleFlight`
