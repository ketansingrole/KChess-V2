# 0097. CI runs its code jobs only for more than documents, and its packaging jobs only for what packaging reads

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
CI's `changes` job asks `cargo xtask scope` what a pull request changes. From 2026-11-13 to 11-20
the packaging jobs ran on 62 of 76 pull request runs, most of them moving a page out of the app
into a crate of its own: that changes the root manifest and the lock and packages nothing new, and
the slowest of those jobs, the Windows upgrade's build, is the longest of a run. A change to the
code packaging runs (`util.rs`, the update patches, `kchess-delta`) once skipped the jobs that test
it. Some actions only run tests, report status or upload the finished App Store package
(`engines`, `headless-tests`, `install-asc`, `install-tools`, `scheduled-report`, `vendor-gpui`,
`windows-linker`); the installer jobs call none of them, so rebuilding installers cannot check
them.

## Decision
`code=true` unless every change is a document no job reads (`docs/`, the site, top-level Markdown
but the notices; the next release's `whats-new` items are read by the app's tests).
`packaging=true` when a change touches a file or folder packaging is made from, an xtask module
packaging runs (those `package/` and `deltas` name, as the Windows upgrade test applies the
patches, and those they name in turn, outside their tests), or the parts of the root manifest and
lock packaging reads: anything in the manifest but its member list, its members' path dependencies
and its lints, and any package in the lock from outside the workspace. An added or removed
manifest counts.

## Consequences
A new file, folder or action packaging uses joins its list, or the package jobs will skip a change
to it.

## Where
- `tooling/xtask/src/check.rs`: `scope`
- `tooling/xtask/src/check.rs`: `PARTLY_PACKAGING`
- `tooling/xtask/src/check.rs`: `changes_packaging`
- `tooling/xtask/src/check.rs`: `packaging_modules`
- `tooling/xtask/src/check.rs`: `is_packaging`
- `tooling/xtask/src/check.rs`: `scope_tells_documents_and_packaging_apart`
