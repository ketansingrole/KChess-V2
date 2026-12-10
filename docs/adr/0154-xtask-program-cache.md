# 0154. CI's `changes` job and the release tag's jobs run xtask's program from a cache keyed by every source it is built from

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
CI's `changes` job, which every other job waits for, spent 26 of its 36 seconds building xtask
from the check cache (2026-11-20). On 2026-11-30 the release tag compiled xtask from scratch in each
of its six jobs, 2.5 to 3.7 minutes apiece and about 9 of the 24 from tag to draft: those jobs
restore no Rust cache, so `cargo xtask` finds no build. A crate xtask comes to build on that the
cache's key leaves out would let a pull request that changes it, or a release, run a program main
built from other sources.

## Decision
`.github/actions/xtask` restores `target/debug/xtask` from a cache keyed by the folders of every
workspace package xtask is built from (its normal and build dependencies, from `cargo metadata`),
the root manifest, the lock, `rust-toolchain.toml` and `.cargo/config.toml`. The release jobs
(`release.yml`, `app-store-build.yml`) restore it unconditionally before any step runs it, and run
`target/debug/xtask`, never `cargo xtask`, in their own steps and the repository actions they use.

## Consequences
A new dependency of xtask inside the workspace joins the key. A release step that needs xtask runs
the restored program, after the restore.

## Where
- `.github/actions/xtask/action.yml`
- `tooling/xtask/src/workflows.rs`: `xtask_sources`
- `tooling/xtask/src/workflows.rs`: `hashed_files`
- `tooling/xtask/src/workflows.rs`: `xtask_program_is_keyed_by_its_sources`
- `tooling/xtask/src/workflows.rs`: `release_steps_building_xtask`
- `tooling/xtask/src/workflows.rs`: `release_jobs_run_the_program_main_built`
