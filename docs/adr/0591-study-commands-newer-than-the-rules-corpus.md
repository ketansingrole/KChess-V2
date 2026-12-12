# 0591. Study commands added after the rules corpus was recorded are told apart before the recorded ones

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
`crates/kchess-testkit/fixtures/rules-corpus.jsonl.gz` holds the answers, refusals included, that
the TypeScript suites recorded for each validator; `crates/kchess-domain/tests/rules_corpus.rs`
replays them, and reads `assertStudyCommandShape` as `StudyCommand`. A command with an unknown
`op` is refused with serde's message, which lists every variant the `op` enum names. Undo's
restore of a chapter (`restoreChapter`) and moving a chapter (`moveChapter`) came after the
recording: naming them in that enum would change the recorded refusals of every unknown command.

## Decision
`RecordedStudyOp` names only the commands the corpus recorded. `StudyCommand`'s check matches
`restoreChapter` and `moveChapter` by their `op` string first, and only then decodes the `op` as a
`RecordedStudyOp`, so an unknown command's refusal still lists the recorded commands alone.

## Consequences
A new study command is matched by its `op` string beside `restoreChapter` and `moveChapter`, not
added to `RecordedStudyOp`. An unknown command's refusal does not name the newer commands. Moving
them into the enum means rewriting the corpus digests (`KCHESS_WRITE_CORPUS=1`) as an intended
change.

## Where
- `crates/kchess-contracts/src/check/library.rs`: `RecordedStudyOp`, `StudyCommand`'s `TryFrom<Value>`, `restore_chapter`, `move_chapter`
- `crates/kchess-domain/tests/rules_corpus.rs`
- `crates/kchess-domain/tests/corpus/misc.rs`: `validator`
