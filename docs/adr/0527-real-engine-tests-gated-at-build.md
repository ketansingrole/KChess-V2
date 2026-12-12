# 0527. The tests that need a real engine run only when its path was set as they were built

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Some engine tests need a real engine: Stockfish, named by `KCHESS_ENGINE_PATH`, or
Fairy-Stockfish, named by `KCHESS_VARIANT_ENGINE_PATH`. CI fetches them into the job's environment
(`.github/actions/engines/action.yml`, through `cargo run -p kchess-core --example
fetch_stockfish` for Stockfish). On a machine without them, a test that quietly returned would
report a pass for a check that never ran.

## Decision
`kchess-core-engine`'s build script sets a cfg (`kchess_stockfish`, `kchess_fairy_stockfish`) when
the variable is set and not empty as the tests are built; without it the tests are ignored, so the
run reports them as skipped. The testkit's `engine` reads the variable at run time and panics when
it is unset, empty or names no file, so a set but wrong path fails the test rather than skipping
it.

## Consequences
A test that needs a real engine is gated on the cfg and finds its engine through `engine`, never by
returning early. Changing the variable reruns the build script, so the set of ignored tests follows
the environment the tests were built in, not the one they run in.

CI sets `KCHESS_ENGINE_PATH` (and may set `KCHESS_VARIANT_ENGINE_PATH`) in the job's environment,
and the engine it names would be used in place of a test's `--engine`, so the command line's tests
remove both from the program they run. Those tests also set `KCHESS_USER_DATA_DIR` to their
scratch profile and remove `KCHESS_SERVICE_BINARY`, so they never open the person's own profile or
the shared service.

## Where
- `crates/kchess-core-engine/build.rs`: `main`
- `crates/kchess-core-testkit/src/engines.rs`: `engine`
- `crates/kchess-core/examples/fetch_stockfish.rs`
- `.github/actions/engines/action.yml`
- `apps/cli/tests/cli.rs`: `kchess_cli_without_environment_engines`, `confined_to_profile`
