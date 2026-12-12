# 0115. Download latest replaces a cloud study only when its moves, names and chapter order are unchanged since

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A study linked to a Lichess study keeps the PGN last downloaded or uploaded (`downloaded_pgn`).
Download latest replaces the local study in place when it is unchanged since, and otherwise keeps
the download as a "(cloud copy)" beside it. Comparing moves alone lost work: a chapter or study
renamed here matched, and the cloud's names were written over the new ones. A copy whose title is
the cloud's with " (cloud copy)" read as renamed and was copied again on every download. A tag
reader that stopped at the first quote of an escaped `\"` found no title, so a renamed study was
taken for unchanged. Lichess uploads chapters by index: chapters moved, added or removed while an
upload was on its way are not on Lichess, and clearing "structure changed" on the study as it was
by the upload's answer let a later upload write them over the Lichess chapters by index
(2026-11-15). The upload's own time on Lichess is not known to KChess.

`StudyCloud::lichess_modified` is the study's `Last-Modified` as Lichess sent it with the download
of `downloaded_pgn`, in milliseconds; a study Lichess has not changed since need not be downloaded
again. It is absent when Lichess did not say, after an upload, and on a link made before it was
kept, and such a copy is downloaded again. `StudyCloud::downloaded_at` is when the study was
downloaded or last uploaded, by this computer's clock, in milliseconds, and is absent on a link
made before it was kept. `structure_changed` means chapters were added, removed or moved since
the download.
Lichess adds a `Site` header to every chapter it sends and writes each chapter's name into a
`ChapterName` header, so a study compared header for header never matches its download.

## Decision
`study_matches` compares the study's name (by either the cloud's name or its copy's), each
chapter's name (from `ChapterName`, else `Event`, else "Chapter N") and the moves. `tag_value`
reads a tag's value with `\"` and `\\` unescaped, as the PGN reader does. `MarkCloud` keeps
"structure changed" unless the study's chapter ids, in order, are the ones uploaded
(`Studies::restructured_since`), and leaves `lichess_modified` empty, so the next check downloads.
An offline copy keeps `lichess_modified` as Lichess said it.

`study_content` compares the moves and annotations with `Site` and `ChapterName` left out; names
are compared on their own by `study_matches`.

On the wire, `markCloud` carries `baseline` (the study as downloaded) and `chapters`, the ids of
the chapters uploaded, in order; a study whose chapters were moved, added or removed since keeps
its structure marked changed.

## Consequences
A change to the comparison must keep names part of it, and a change to uploads must keep sending
the uploaded chapter ids. A download without one tagged chapter name cannot tell names apart from
moves. After an upload, the next check always downloads once.

## Where
- `crates/kchess-core-store/src/store/studies.rs`: `study_matches`, `tag_value`, `chapter_name`, `study_name`, `offline`, `Studies::restructured_since`, `apply` (`StudyCommand::MarkCloud`)
- `crates/kchess-domain/src/library.rs`: `StudyCloud`
- `crates/kchess-domain/src/pgn.rs`: `study_matches`, `study_content`, `study_document_pgn`
- `crates/kchess-contracts/src/types/studies.rs`: `StudyCommandFields::MarkCloud`
