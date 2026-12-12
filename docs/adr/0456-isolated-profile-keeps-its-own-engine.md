# 0456. A profile other than the app's own keeps its own engine and imports no earlier database

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The app and the command line both start the core from `kchess_client::Layout`, so a profile and
its engines must mean the same to both. A frontend opens `KCHESS_USER_DATA_DIR` when it is set and
not empty, else the app's own profile (`kchess_delta::installed::own_profile`); a test or
`kchess-cli --data-dir` names another. The app's own profile keeps its downloaded Stockfish in the
person's `~/.kchess/engines/stockfish/current`. On 2026-11-11, `kchess-cli --data-dir <scratch>`
installed and deleted the engine in that folder, which the app's scratch profiles never touch.

Only macOS releases from before the profile folders kept an earlier database, at
`~/.kchess/kchess.db`; it is imported once into the person's own profile.

## Decision
A profile is isolated when it is not the app's own (`Layout::isolated`). An isolated profile keeps
its managed engine under its own `engines/stockfish/current`, and its `legacy_database_path` is
`None`, so it never imports the earlier database. Only the app's own profile, on macOS, is given
`~/.kchess/kchess.db` (`legacy_database`).

## Consequences
Working in a scratch, test or `--data-dir` profile never touches the person's engine or their
earlier data. A new per-person resource that lives outside the profile folder must likewise be
kept inside an isolated profile. An isolated profile downloads its own engine.

## Where
- `crates/kchess-client/src/layout.rs`: `Layout::profile`, `Layout::isolated`, `Layout::config`,
  `legacy_database`, the tests `a_scratch_profile_keeps_its_own_engine` and
  `only_a_macos_profile_of_ones_own_imports_the_earlier_database`
- `crates/kchess-delta/src/installed.rs`: `own_profile`
- `apps/cli/tests/cli.rs`: `a_scratch_profile_keeps_its_own_engine` (the 2026-11-11 regression,
  through the command line with `--data-dir` alone)
