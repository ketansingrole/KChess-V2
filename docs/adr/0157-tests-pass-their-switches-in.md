# 0157. Tests pass their switches in; nothing sets a switch for the whole process

Status: Accepted, 2026-12-10. Supersedes 0020.

## Context
0020 kept test overrides of the `KCHESS_*` switches in a process-wide map that every read of a
switch looked in first, and that `forward` copied into a service the process started. Every test
of a binary shared that map: the app's end-to-end tests set it once for all of them, and a test
that wanted another value had to be alone in its binary (the service's start test).

## Decision
`kchess_host::env` only reads the process's environment. What a test changes it passes to the
code it starts: the app's tests hand the app a `kchess_client::Layout` with their switches over
the environment's (`Layout::with`, `Layout::without`; the app holds it as `core::AppLayout`), and
a service is told its runtime folder by `Start::runtime`, which it is started with
(`--runtime`).

## Consequences
A new switch a test must set is read from the `Layout` (or another value the code is given), not
from the environment where the code needs it. Tests in one binary can use different values side
by side.

## Where
- `crates/kchess-host/src/env.rs`: the reads
- `crates/kchess-client/src/layout.rs`: `Layout::with`, `Layout::without`, `Layout::update_feed`
- `crates/kchess-client/src/client.rs`: `Start::runtime`
- `apps/gpui/src/core.rs`: `AppLayout`
- `apps/gpui/src/e2e/mod.rs`: the tests' layout
