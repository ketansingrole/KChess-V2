# 0374. `release-verify` requires the release commit's push CI to have run and passed every job but the nightly-only ones

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
On a push to main the packages, the Snap and the Windows upgrade run only for a release commit
(ADR 0151); before, each of them first failed after a tag. Some CI jobs run only on main's nightly
run (their `if:` requires `github.event_name == 'schedule'`): the package caches and the scheduled
report. Once they were added, every release commit's push CI skipped them and `release-verify`
refused it (2026.11.8, 2026-11-21).

Windows checkouts with `core.autocrlf` write Cargo.lock with CRLF line endings. The App Store
takes the same notes as the release, and refuses some text. CI's artifacts expire.

## Decision
`release-verify` (`verify`, `metadata`) checks that the version is a release version, that
Cargo.lock gives `kchess-gpui` that version whatever its line endings (`lock_names_version`), that
the notes have its section and no problems and are plain enough for the App Store
(`store_notes::plain`), and that a tag build's tag names it exactly.

`verify_release` then requires the commit's push run of `ci.yml` on main to be completed and
successful with every job passed (`ci_verdict`), except a job in `NIGHTLY_ONLY` that was skipped.
A manual Release build of a branch in Actions builds downloads only and skips the CI check
(`needs_ci`); run by hand or by a tag build, it is required.

For packaging, the verified run's id is passed on (`ci-run`) only while all three
`release-binaries-*` artifacts are unexpired (`export_artifact_run`); otherwise packaging builds
from the verified sources.

## Consequences
A job that runs only nightly must be listed in `NIGHTLY_ONLY`, and only such a job:
`the_nightly_only_jobs_are_cis` reads ci.yml and fails otherwise. Notes the App Store would refuse
are rewritten before the tag, not after.

## Where
- `tooling/xtask/src/release.rs`: `verify_release`
- `tooling/xtask/src/release.rs`: `metadata`
- `tooling/xtask/src/release.rs`: `lock_names_version`
- `tooling/xtask/src/release.rs`: `needs_ci`
- `tooling/xtask/src/release.rs`: `ci_verdict`
- `tooling/xtask/src/release.rs`: `NIGHTLY_ONLY`
- `tooling/xtask/src/release.rs`: `the_nightly_only_jobs_are_cis`
- `tooling/xtask/src/release.rs`: `export_artifact_run`
- `.github/workflows/ci.yml`
- `.github/workflows/release.yml`
