# 0095. Tests run under coverage floors measured on Linux, which only ratchet up

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Coverage drops silently when tests are removed or new code goes untested. `cargo llvm-cov` measures
it; on Linux on 2026-12-09 the workspace without the GPUI app and this tooling measured lines
77.92%, regions 77.21%, functions 76.01%. The floors were 95/93/94 until that day's purge of tests
that gave no clear signal (4,165 headless tests to 1,125), which took the drop. The app's UI crates
measured lines 40.72%, regions 39.53%, functions 39.88% under their own tests after the same purge
(82/82/80 before it). The GPUI app's views and the UI crates' views are checked by running the app
(its end-to-end suite), not by these totals; the app's unit tests still run, outside them.

A test process killed while writing its profile leaves a corrupt one, and llvm-profdata then
refuses to merge any: CI's check failed twice with every test passed ("file header is corrupt …
no profile can be merged"). cargo-llvm-cov asks before installing the pinned toolchain's
llvm-tools, which a command run by xtask (stdin closed) cannot answer.

## Decision
Two gates: the workspace without the app, its UI crates and this tooling (`check`), and the UI
crates under their own tests (`ui-tests`, CI's `gpui` job on Linux). Each floor is a whole
percentage rounded down from the measured total, and the run fails below one. Each UI crate also
has its own floor of lines covered, a point under what it measured, so one crate's lost tests
cannot hide behind the others' in the total; every UI crate has one, and the log lists each
crate's measure so a floor is ratcheted from CI's own run. `llvm-tools-preview` is left out of
`rust-toolchain.toml`'s components so only the jobs that measure download it, and is installed
(a no-op when present) before `cargo llvm-cov` runs. `cargo llvm-cov` runs with
`--failure-mode all`: the profiles that merge still measure the code, and only when none can be
merged is the run refused.

## Consequences
Ratchet a floor up when the measured total rises; never lower one without a measurement that
explains the drop. A new UI crate names its floor (`every_ui_crate_has_a_floor_of_its_own`).

## Where
- `tooling/xtask/src/check.rs`: `FLOORS`
- `tooling/xtask/src/check.rs`: `UI_FLOORS`
- `tooling/xtask/src/check.rs`: `UI_CRATE_FLOORS`
- `tooling/xtask/src/check.rs`: `crates_against_floors`
- `tooling/xtask/src/check.rs`: `COVERAGE_TOOLS`
- `tooling/xtask/src/check.rs`: `coverage_commands`
- `tooling/xtask/src/check.rs`: `coverage_args`
- `tooling/xtask/src/members.rs`: `uncovered`
