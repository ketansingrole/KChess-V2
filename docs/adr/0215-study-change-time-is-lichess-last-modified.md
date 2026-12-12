# 0215. A study's change time is Lichess's own `Last-Modified`, never this computer's clock

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
KChess checks whether a linked study changed on Lichess by comparing a later time with the time
of its download. This computer's clock may run ahead of Lichess's, and an edit may land between
Lichess writing the PGN and KChess keeping it, so a local time can hide a change. Lichess sends
`Last-Modified` with a study's PGN, always as an IMF-fixdate (`Tue, 01 Dec 2026 19:58:03 GMT`).

The time travels on the wire as `modified`, Lichess's `Last-Modified` in milliseconds, absent when
Lichess sent none: on a study's download (`LichessStudyDownload`), on each study of an export of
every study of an account (`LichessStudyCopy`), and on the `offline` study command that keeps a
downloaded study as a local one, as the download that brought its chapters said. It is what a
later check of the study compares with.

## Decision
A study download keeps the `Last-Modified` of its answer (`lichess_study_chapters`).
`study_modified` asks for the same header with `HEAD`, so nothing is downloaded. An export of
every study (`export_all_studies`) gives its one `Last-Modified` to each study in it: none changed
after it was written. `http_date_ms` reads only the IMF-fixdate form, in milliseconds, and
answers none for anything else.

Download latest on the Studies page's Lichess tab asks `LichessStudyModified`
only when the offline copy holds Lichess's time (`lichess_modified`), and compares the answer with
that time, never with this computer's clock. A copy with no time (an upload, an older copy) is
downloaded; so is one when Lichess gives no time or the question fails, and the download then
reports what is wrong.

## Consequences
A missing or unreadable header leaves the time empty, and the next check downloads. Another date
form from Lichess would read as none.

## Where
- `crates/kchess-core-lichess/src/lichess/studies.rs`: `lichess_study_chapters`, `export_all_studies`, `study_modified`, `http_date_ms`
- `crates/kchess-page-studies/src/lichess.rs`: `StudiesPage::download`
- `crates/kchess-contracts/src/types/studies.rs`: `LichessStudyDownload`, `LichessStudyCopy`, `StudyCommandFields::Offline`
