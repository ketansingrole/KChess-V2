# 0116. A study command reads only its target and writes only what changed

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The study library is one logical document of at most `MAX_DOCUMENT` text units, stored as a row
per study. Several windows send commands to one core, and the write lock is shared with every
other write of the profile.

## Decision
An incremental command reads only the study it names (`StudyBodies::Only`); the other studies are
carried as `Stored::Unread` with their order and their persisted size (`textUnits`). Each study
read whole is serialized and sized once, and that size backs both the document-size check and its
row. Only changed studies are written; the others keep their bodies and row identities and at most
their position changes. A command that changed nothing (an empty rename, a missing target) takes no
write lock and runs no transaction: `migrate_studies` has already ensured the marker document.
The answer of an incremental command carries the changed studies and the whole order.

`StudyCommandResult` carries the study or chapter made or kept (`id`), whether a cloud copy was
kept apart (`conflict`), the study removed (`removed`), and `studies`: every study, or for an
incremental command only the changed ones, with every study's id in `order`.

## Consequences
`textUnits` must stay true for every row: a size no study can have is damage
(`DAMAGED_STUDIES`), never summed. A new command must leave `Studies::items` equal to what it read
when it changes nothing.

## Where
- `crates/kchess-core-store/src/store/studies.rs`: `read_command_studies`, `stored_sizes`, `finish_studies`, `Stored`
- `crates/kchess-core-store/src/store/library_import.rs`: `read_study_rows`
- `crates/kchess-contracts/src/types/studies.rs`: `StudyCommandResult`
