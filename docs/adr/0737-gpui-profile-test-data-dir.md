# 0737. A test's profile is a thread-local, not KCHESS_USER_DATA_DIR

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
`KCHESS_USER_DATA_DIR` picks the profile for a whole process. Tests run in parallel on their own
threads in one process, so a process-wide variable cannot give each test its own profile.

## Decision
Under `cfg(test)`, `data_dir` first reads a per-thread profile, `TEST_DATA_DIR`, which the
end-to-end harness (`Harness::boot`) sets; without one it resolves the profile through
`kchess_client::Layout` as the release build does.

## Consequences
Test code that needs an isolated profile sets the thread-local, never the environment variable.
Work moved to another thread inside a test does not see that profile.

## Where
- `apps/gpui/src/profile.rs`: `TEST_DATA_DIR`, `data_dir`
