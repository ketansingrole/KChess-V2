# 0151. A push to main of an untagged version is a release commit, and only its push builds with the release profile, thin LTO on macOS

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
2026.11.8's release-verify fix merged after the version change; CI skipped its packaging, and
release-verify refused the only commit that had the fix. A version change's pull request is a
release commit too, and building it with the release profile built every package twice
(2026-11-30: 46 minutes), as its push builds the same packages again. A macOS release build took
45 minutes with fat LTO on CI's runner and 24 with thin LTO; on Linux and Windows thin LTO built no
faster (2026-11-30, `docs/benchmarks/2026-11-30-thin-lto.md`).

## Decision
CI's `changes` job answers `release=true` for the version change, pushed or in its pull request,
and for every later push to main while that version has no tag; not for another branch or a later
pull request, and not once the version is tagged. It answers `release-profile=true` only for a
push. CI's packages take their profile (`CARGO_PROFILE_RELEASE_*`, `windows-upgrade`'s `fast`)
from `release-profile`, not `release`. Every release build of the programs, CI's, the tag's
source build and the App Store's, links with thin LTO on macOS and fat LTO elsewhere.

## Consequences
A fix merged after a version change is packaged and can be released without a new version. A
version's pull request packages with the fast profile, so the release profile's build runs once.

## Where
- `.github/workflows/ci.yml`
- `.github/workflows/release.yml`
- `.github/workflows/app-store-build.yml`
- `.github/workflows/windows-upgrade.yml`
- `tooling/xtask/src/workflows.rs`: `release_decision`
- `tooling/xtask/src/workflows.rs`: `a_push_of_an_untagged_version_is_a_release_commit`
- `tooling/xtask/src/workflows.rs`: `packages_take_their_profile_from_the_release_profile`
- `tooling/xtask/src/workflows.rs`: `macos_release_builds_link_with_thin_lto`
