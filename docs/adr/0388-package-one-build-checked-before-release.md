# 0388. `cargo xtask package` builds once, adds the Snap and the App Store's package beside, and refuses a development build or a missing package

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
CI packs the Snap from the same build that made the AppImage and the .deb, and caches the
packaging build's dependencies between runs (the `package-cache` job in
`.github/workflows/ci.yml`), so it needs to build without packaging and to package without
building. The App Store's package goes to the store alone, with no manifest, checksums or release
asset. A test installer must be numbered above every release without editing the workspace
version (`.github/workflows/windows-upgrade.yml`), and the app reads its version from the same
variable (`apps/gpui/build.rs`, `crates/kchess-client/build.rs`). Debug builds draw a development
badge in the sidebar, whose element id is `kchess-dev-build-badge`
(`apps/gpui/src/shell/sidebar.rs`); a release binary must not contain it. A release must never go
out without one of the packages its platform releases. The scripts and archives packaging writes
are the same on every platform; only the platform tools differ.

## Decision
- `--build-only` runs only the release build (`compile`); `--skip-build` packages what is already
  built.
- `clear_out` empties `apps/gpui/dist/` unless the run adds the Snap (`--snap`) or the App Store's
  package (`--mas`) beside the others. `--mas` writes only to `dist/mas` and skips the checks and
  `SHA256SUMS.txt`.
- `KCHESS_PACKAGE_VERSION`, when set and not empty, is the packages' version, as it is the app's.
- `build` fails when the app holds `DEV_BUILD_MARKER`; `check_released` fails unless every package
  `released` names is in `dist/` and not empty.
- The macOS and App Store modules are compiled for tests on every Unix, so their writers are
  tested on Linux too.

## Consequences
`DEV_BUILD_MARKER` and the sidebar badge's id must stay the same string, or the check passes
nothing. `KCHESS_PACKAGE_VERSION` is read the same way by packaging and by both build scripts.
A new released package kind is added to `released`.

## Where
- `tooling/xtask/src/package/mod.rs`: `run`, `options`, `clear_out`, `build`,
  `verify_no_dev_build`, `DEV_BUILD_MARKER`, `released`, `check_released`
- `apps/gpui/src/shell/sidebar.rs`: `dev_build_badge` (compiled only with `debug_assertions`; its
  element id `kchess-dev-build-badge` is what packaging looks for)
- `apps/gpui/build.rs`: `main` (reads `KCHESS_PACKAGE_VERSION`, else the workspace version, as
  `KCHESS_VERSION`)
- `crates/kchess-client/build.rs`
- `tooling/xtask/src/package/mac.rs`: compiled for tests on every Unix (`cfg_attr(not(target_os = "macos"), allow(dead_code))`)
