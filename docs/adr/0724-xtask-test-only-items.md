# 0724. A crate the app's tests build holds no test-only item but a test module

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The app's tests build each UI crate without `cfg(test)`, so an item compiled only for the crate's
own tests is missing from them. History's `search_lichess`, test-only on macOS, failed only the
macOS build (2026-11-19), and an earlier `cfg(test)` check went quiet without anyone seeing it.

## Decision
The boundary check reports, as `path:line`, every `#[cfg(...)]` naming `test` on an item other than
a module, in the crates the app's tests build (outside `apps/`). Anything the app's tests use sits
behind the crate's `test-support` feature as well, or `real-core`, which turns `test-support` on
and adds a real core for the crates' own tests (the app's tests embed theirs).

## Consequences
A helper the app's tests need is gated on `test-support`, not `cfg(test)` alone. A new feature that
stands for test support must be added to the check's exceptions.

## Where
- `tooling/xtask/src/boundaries/test_only.rs`: `test_only_items`,
  `the_app_crates_compile_for_the_apps_tests_as_for_their_own`
