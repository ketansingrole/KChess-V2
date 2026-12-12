# 0164. A library document that is damaged or from a newer release is kept, not replaced

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Writes to the library's documents used to start from what could be read: one damaged byte in the
drills made the next review's drills replace them all, and answering one repertoire line over a
schedule a newer release wrote kept only that line. An unversioned repertoire schedule existed only
as a development format.

## Decision
Before writing a document, the store checks it with `assert_replaceable`: a document that does not
parse, does not have the shape this release reads, or has a newer version than it knows is kept,
and the write is refused with `DAMAGED_DOCUMENT`. Reading still works, so the rest of the library
opens. The repertoire schedule checks only its version: an unversioned schedule is replaced, a
newer one is kept.
The notification centre's history is a versioned document too. `stored` reads it as none when it
is not JSON, does not have this release's shape or has another version (a missing document is
empty); `list` then shows nothing, and `change` refuses every write with `DAMAGED_DOCUMENT`, so
the history is kept.

The study library is checked when it is read, not only before a write: `stored_studies` refuses it
with `damaged_studies` when it is over `MAX_DOCUMENT`, is not JSON, decodes to fewer studies than
its `items` hold (`item_count`, counted without copying), or repeats a study's id, so the next
mutation never silently drops an invalid or extra study. `damaged_studies` carries
`ErrorKind::Damaged`, and `library` tells that refusal apart by its kind, not its words: it logs
`DAMAGED_STUDIES`, opens the rest of the library with no studies and reports the damage as
`study_error`.

## Consequences
Every document write goes through `assert_replaceable` with its known version and shape. A player
with a damaged document keeps it until it is restored, rather than losing it to a save.

## Where
- `crates/kchess-core-store/src/store/library.rs`: `review_repertoire_line`, `write_mistakes`, `mistakes_readable`, `write_joined`, `write_misses`, `write_broadcast_alerts`
- `crates/kchess-core-store/src/store/documents.rs`: `assert_replaceable`, `DAMAGED_DOCUMENT`
- `crates/kchess-core-store/src/store/notifications.rs`: `stored`, `change`, `VERSION`
- `crates/kchess-core-store/src/store/documents.rs`: `stored_studies`, `damaged_studies`,
  `DAMAGED_STUDIES`, `item_count`
- `crates/kchess-core-store/src/store/library_import.rs`: `library`
- `crates/kchess-contracts/src/types/library.rs`: `Library::study_error`
