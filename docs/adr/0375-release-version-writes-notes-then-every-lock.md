# 0375. `release-version` refuses before it changes anything, then moves the notes and every Cargo.lock to the new version

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The app shows each release's notes from `apps/gpui/WHATS_NEW.md`; a release with an empty
`## Unreleased` section would be shown as an update with no notes. The items of the next release
are written one by one, each in its own pull request, as files in `apps/gpui/whats-new`; what the
release as a whole is about can only be written once they are all in. That folder also holds its
README and, on macOS, files the system hides there (`.DS_Store`).

Two workspaces have a Cargo.lock that names the workspace crates' versions: the root and the fuzz
targets' (`fuzz/`, which builds on `kchess-domain` and `kchess-readers`). When 2026.11.8 was
prepared the fuzz lock stayed at 2026.11.7, and `check` refused it (2026-11-21).

## Decision
`release-version` (`next`) reads and checks everything first: the next version from origin's
tags, the items in `apps/gpui/whats-new` (not its README nor a hidden file, `is_next_item`), and
the notes they make (`date_notes`). It refuses when `## Unreleased` has no items, or, once its
items are grouped, no summary; the heading is matched as its own line, not a mention of it in the
file's introduction. Only then does it write Cargo.toml and the notes, delete the item files so
the next release starts with none, and run `cargo update --workspace --offline` for every
manifest in `LOCKED`: the root's and `fuzz/`'s.

## Consequences
A refused `release-version` leaves the tree unchanged. A new workspace with its own Cargo.lock
must be added to `LOCKED`; `a_new_version_updates_every_lock` fails until it is.

## Where
- `tooling/xtask/src/release.rs`: `next`
- `tooling/xtask/src/release.rs`: `date_notes`
- `tooling/xtask/src/release.rs`: `is_next_item`
- `tooling/xtask/src/release.rs`: `LOCKED`
- `tooling/xtask/src/release.rs`: `a_new_version_updates_every_lock`
- `docs/releasing.md`
