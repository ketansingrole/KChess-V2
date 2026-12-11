# 0491. A saved export keeps its extension, and each export answers only to its own cancel token

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Windows' save dialog filters on All files and hides known extensions, so a name the person
retypes there easily loses the export's `.gif`, `.png` or `.pgn`. Exports can be cancelled, and a
cancelled export may still be finishing its background work when the next one starts.

## Decision
`choose_new_path` starts in Downloads and passes the chosen path through `with_extension`: when the
typed name has no extension, the suggested name's extension is added, unless a file of that name
already exists, which the dialog never confirmed replacing; then the path is kept as chosen.
`Exporter::save` gives each export its own `Arc<AtomicBool>` token, and progress and the finish of
an export change the `Exporter` only while `Exporter::runs` says that token is still the current one.

## Consequences
A change to the save path must not overwrite a file the dialog did not confirm. A change to
exporting must keep a finishing, cancelled export from clearing or overwriting the progress of the
one that replaced it.

## Where
- `crates/kchess-ui-board/src/export.rs`: `choose_new_path`, `with_extension`, `Exporter::save`, `Exporter::runs`
