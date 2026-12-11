# 0376. `ci-times` finds flaky tests in every failed job's log, not only in runs of one commit that failed and then passed

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A flaky test is mostly met by a new push, not by running the same commit again: from 2026-11-13
to 11-20, 22 CI runs failed, none was run again, and the report said "no flaky test". Every
change reaches main only after passing its pull request's tests, so a test that fails on main
most likely failed by chance; so does one that fails on two branches or more. The `ci-passed`
job fails whenever another job does and passes once they all do, so it says nothing of its own.
cargo-nextest reports a failure as a `FAIL [` or `TIMEOUT [` line, numbering each test
(`( 687/1109) crate::binary name`), and its output also carries the failed test's own
`cargo test` lines under a shorter name.

## Decision
- The log of every failed job but `ci-passed` is read, and the tests it names are collected.
- A test that failed on main (a push, not a pull request) or on more than one branch is reported
  as most likely flaky, most failures first; so is a job that failed and then passed on the same
  commit, in a later attempt or another run, compared by its full name.
- A log's tests are nextest's `FAIL [` and `TIMEOUT [` lines, without nextest's numbering and
  terminal colours; only where nextest did not run are `cargo test`'s `test … ... FAILED` lines
  read, so a test is not named twice.
- A run's own time counts only runs no newer push cancelled and whose first attempt had no
  cancelled job.

## Consequences
A flaky test shows within a week even when nobody runs a commit again. A change to nextest's
output or to how CI names `ci-passed` must change `failed_tests` or the filters with it.

## Where
- `tooling/xtask/src/ci_times.rs`: `report_for`, `flaky_failures`, `recurring_failures`,
  `failed_tests`, `strip_escapes`, `run_times`
