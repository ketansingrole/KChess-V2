# 0319. Every thread a core runs on has an 8 MiB stack

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
macOS and Linux give a main thread 8 MiB of stack; Windows gives its main thread 1 MB, and a
tokio worker gets 2 MiB by default. A sign-in overflowed a smaller stack in a debug build. In the
shared service an overflow aborts the core for every window and command at once. Until
2026-11-11 the app built its own runtime on the default 2 MiB worker stack, so its embedded core
ran on less than the command line's and the service's.

## Decision
`CORE_STACK` is 8 MiB, and `core_runtime` builds the multi-threaded runtime every frontend (and
the service) runs its core on with that stack size. The command line also runs its main work on a
thread of that size.

## Consequences
A frontend or the service must build its core's runtime with `core_runtime`, never its own.
`the_core_runtime_holds_a_deep_call` runs past the default 2 MiB worker stack (at least 3 MiB of
frames) to keep that true.

## Where
- `crates/kchess-client/src/handle.rs`: `CORE_STACK`, `core_runtime`,
  `the_core_runtime_holds_a_deep_call`
- `apps/cli/src/main.rs`: `main`
- `apps/gpui/src/core.rs`
- `crates/kchess-service/src/bin/kchess-service.rs`
