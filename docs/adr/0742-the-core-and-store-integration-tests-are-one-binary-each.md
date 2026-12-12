# 0742. The core's and its services' integration tests are one test binary each

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Each file under the core's integration tests was its own binary. Linking some forty of them made
every change to the core wait for the linker: 45 s to rebuild them after an edit (reported as
measured 2026-11-06). The store's integration tests ran in `kchess-core`'s, so an edit to them
rebuilt the whole core before they could run. [0014](0014-kchess-core-chesscom-test-binary.md) and
[0740](0740-kchess-core-lichess-test-binary.md) record the same for the Chess.com client and the
Lichess service. The voice model's and speech recognizer's tests, the game database's and the
engine services' ran in `kchess-core`'s too, with the same cost.

## Decision
The core's tests are modules of one binary, `tests/core/main.rs`. Tests that need the whole process
(a panic hook, a counting allocator) stay binaries of their own beside that directory. The Lichess
fixtures come from `kchess-core-testkit`, which the Lichess service's tests share.

The store's tests build against `kchess-core-store` alone, as one binary (`tests/store/main.rs`
with its modules), sharing the profile helper of `kchess-core-testkit`
(`kchess_core_testkit::store`) with `kchess-core`'s tests. What starts a `Core` stays in
`kchess-core`'s tests.

The voice model's and the speech recognizer's tests build against `kchess-core-voice` alone, as one
binary (`tests/voice/main.rs` with its modules `voice_model` and `voice_recognizer`), with the wire
recordings of `kchess-core-testkit` checked on this crate's `tests/wire`. The game database's tests
build against `kchess-core-gamedb` alone, as one binary (`tests/gamedb/main.rs` with its modules),
sharing the host helpers of `kchess-core-testkit`. What starts a `Core` stays in `kchess-core`'s
tests.

The engine services' tests build against `kchess-core-engine` alone, as one binary
(`tests/engine/main.rs` with its modules). What starts a `Core` stays in `kchess-core`'s tests.

## Consequences
A new core integration test is a module of `main.rs`, not a new test target, unless it needs the
whole process. New store, voice, game database and engine service tests are modules of their
crate's binary, not new test targets or tests in `kchess-core`.

## Where
- `crates/kchess-core/tests/core/main.rs`: the module list
- `crates/kchess-core-store/tests/store/main.rs`: `support`
- `crates/kchess-core-testkit/src/store.rs`: the shared profile helper
- `crates/kchess-core-testkit/src/lichess_http.rs`: the shared Lichess fixtures
- `crates/kchess-core-voice/tests/voice/main.rs`: `wire`, `voice_model`, `voice_recognizer`
- `crates/kchess-core-gamedb/tests/gamedb/main.rs`: `support`
- `crates/kchess-core-testkit/src/host.rs`: the shared host
- `crates/kchess-core-engine/tests/engine/main.rs`: the module list
