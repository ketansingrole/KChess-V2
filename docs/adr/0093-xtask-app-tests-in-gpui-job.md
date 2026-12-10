# 0093. The app's and its UI crates' tests run in CI's Linux `gpui` job, not in `check`

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The app's and its UI crates' tests build GPUI. Built in CI's check job without coverage's
instruments, beside the instrumented build the `gpui` job makes anyway, they cost 2 min 45 s with a
warm cache and 7 min 38 s without (2026-11-19). The UI crates' coverage gate is itself costly: a
second, instrumented build of GPUI and the UI crates, and slower tests. On 4 shared cores
(2026-12-05) the UI crates' tests took 47 s built plainly and 4 min 48 s instrumented, both warm,
most of it the picture reader's corpus test in `kchess-ui-reader` (18 s plainly, 164 s
instrumented). CI's Linux `gpui` job took 268–360 s (`ui-tests` 53–80 s of it, eight green runs of
main that day), well under the Windows `headless` job's 791–893 s that the run waits on.

## Decision
`check --without-app-tests` (CI's check job) leaves the app's and its UI crates' tests to the
`gpui` job, which runs them on Linux beside it: the app's under `cargo test`, the UI crates' under
`ui-tests`, behind their own coverage gate when cargo-llvm-cov is installed. Plain `check`, as the
pre-push hook runs it, runs them all. The tooling's and the test helpers' tests always run in
`check`, outside the coverage gate.

## Consequences
Moving the UI crates' gate into the check job would add the instrumented GPUI build to it. The
`gpui` job's time stays under the Windows `headless` job's while it is not the run's longest.

## Where
- `tooling/xtask/src/check.rs`: `check`
- `tooling/xtask/src/check.rs`: `with_app_tests`
- `tooling/xtask/src/check.rs`: `uncovered`
- `tooling/xtask/src/check.rs`: `ui_tests`
- `.github/workflows/ci.yml`: the `check` and `gpui` jobs
