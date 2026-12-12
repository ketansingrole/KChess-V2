# 0385. The next release's notes are one file per item, in three groups, each item a short line

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
`apps/gpui/WHATS_NEW.md` is what the app shows after an update, the GitHub release's text and
the App Store's What's New. When every pull request added its line to the same `## Unreleased`
list, any two open at once conflicted. Players read an item at a glance and skip a longer one
however much it holds. Sections published before items were grouped list `- **Title**: text`
items alone, and players have already read them that way.

## Decision
Each item of the next release is a file of its own in `apps/gpui/whats-new`, named
`<name>.added.md`, `<name>.changed.md` or `<name>.fixed.md`, holding one plain sentence; the
folder's `README.md` is the only file that is not an item. `with_next` lists them under
`## Unreleased`, after the items already there, each group in file name order, and
`cargo xtask release-version` writes them into the file as it dates the section
(`## 2026.11.4 (2026-11-20)`) and deletes them. A section opens with a summary of at most 400
characters, then lists items under `### Added`, `### Changed` and `### Fixed`; an item, title and
text together, is at most 280 characters. Sections released before the groups are read as they
were published, and must give each item a `**Title**`.

The app's build script lists the items for the app (`next_notes` writes `$OUT_DIR/whats_new.rs`,
`(name, text)` by file name, which `apps/gpui/src/whats_new.rs` includes as `NEXT`), since the
items are a folder's files and not known one by one. It watches the folder itself, so Cargo
builds again when an item is added or removed, and leaves out `README.md` and any hidden file
the system puts there (macOS's `.DS_Store`).

## Consequences
A pull request adds or edits only its own file, so notes never conflict. A group other than
Added, Changed or Fixed, an item outside the groups of a grouped section, or an item or summary
over its limit is refused. The ungrouped, titled form must stay readable for as long as old
sections remain in the file.

## Where
- `crates/kchess-delta/src/notes.rs`: `NEXT`, `MAX_ITEM`, `MAX_SUMMARY`, `next_item`, `with_next`, `problems`
- `tooling/xtask/src/release.rs`
- `apps/gpui/whats-new/README.md`
- `apps/gpui/src/whats_new.rs`: `the_next_releases_items_are_files_of_their_own`, `the_shipped_notes_are_well_formed`
- `apps/gpui/build.rs`: `next_notes`
