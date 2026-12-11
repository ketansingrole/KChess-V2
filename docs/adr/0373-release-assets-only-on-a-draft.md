# 0373. A tag-push build attaches its files only to a draft release, and only the latest release's checked Snap reaches the store

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A published GitHub release's assets are permanent.
`gh release upload --clobber` only replaces files of the same name, so a draft retried with fewer
files kept the ones no build made. `gh release create` without `--verify-tag` invents the tag at
the default branch's HEAD when it is missing. The Mac App Store installer package (`.pkg`, however
it is named) installs only from the store. The Snap store's stable channel must not go back to an
older release.

## Decision
`attach-draft-release` (`attach_draft`) runs only in a tag-push workflow (`pushed_tag`). It
refuses any `.pkg` (`is_app_store_package`) and a tag whose release is already published: a fix
ships as the next version. For an existing draft it uploads with `--clobber`, then deletes every
asset it did not upload. Otherwise it creates the draft with `--verify-tag`, titled
`KChess <version>`, its text the version's notes from `apps/gpui/WHATS_NEW.md` as reviewed in the
release commit, which through it are also the App Store's What's New.

`download-release-snap` (`download_snap`) refuses unless the tag is the latest published release,
and the Snap must be listed exactly once in SHA256SUMS.txt with its own digest (`verify_snap`).

## Consequences
A draft's assets are exactly the last build's. A release cannot be republished with new files;
the version must advance.

## Where
- `tooling/xtask/src/release.rs`: `attach_draft`
- `tooling/xtask/src/release.rs`: `is_app_store_package`
- `tooling/xtask/src/release.rs`: `download_snap`
- `tooling/xtask/src/release.rs`: `verify_snap`
- `.github/workflows/release.yml`
- `.github/workflows/snap-publish.yml`
- `docs/releasing.md`
- `crates/kchess-updater/src/lib.rs`: `Release` (its `body` is the version's `WHATS_NEW.md` notes)
