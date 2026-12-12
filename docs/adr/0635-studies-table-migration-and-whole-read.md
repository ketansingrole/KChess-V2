# 0635. Studies move to the `studies` table once, marked by version 3, and a read that cannot read every row refuses them all

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Earlier releases kept the whole study library in one `studies` document. This release keeps a row
per study in the `studies` table and a row per chapter in `study_chapters` (ADR 0114), and the
document stays behind as a marker. The marker is JSON written through a document write, so the
text read back can differ from the text written: extra keys, whitespace, key order, and a number
that is `3` as an integer reads back as `3.0`. A study whose row was left whole by the chapters
migration, because it could not be read then, still holds its chapters in its own body. Every
edit of the studies starts from a read of them: a read that left out a row it could not decode
would let the next write drop that study.

The file is `library_import.rs` because `store::import` (`import.rs`) already holds the
JSON-backup and legacy-database profile migration.

## Decision
- `migrate_studies` treats the document as migrated when its `version` reads as the number 3,
  whatever else it holds, and otherwise moves its studies into an empty `studies` table and writes
  `{ "version": 3 }`, in one transaction (or the caller's), so on any failure the earlier
  document stays unchanged. A non-empty table beside an unmigrated document is damage.
- `read_study_rows` refuses the whole read (`damaged_studies`) when a row does not decode, a row
  is stored under another id than its study's, or there are more rows than `MAX_STUDIES`.
- `decode_study_row` reads a study's chapters from `study_chapters` only when its row has no
  `chapters`; a row that still holds them is read as it is.
- `library` reports a refused studies read as `study_error` with no studies, and logs
  `DAMAGED_STUDIES`, so the rest of the library still opens.

## Consequences
The marker check must compare the parsed number, never the text. A new way of reading studies
must refuse, not skip, a row it cannot read; the price is that one damaged row hides every study
until it is restored. Rows with inline chapters must stay readable until a migration rewrites
them.

## Where
- `crates/kchess-core-store/src/store/library_import.rs`: `migrate_studies`, `read_study_rows`, `decode_study_row`, `library`
- `crates/kchess-core-store/src/store/import.rs`
