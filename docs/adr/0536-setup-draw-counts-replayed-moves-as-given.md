# 0536. A setup's repetition and fifty-move count reads its replayed moves as given

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
`replay_setup` trims each UCI move before it plays it, but keeps the move's text as it was given
in what it reports as played. The recorded rules suite pins `setupDrawReason`'s answers.

## Decision
`setup_draw_reason` counts repetitions and the fifty-move rule over the replayed moves' texts as
given, untrimmed, so a padded move ends the count there, even though the replay played it.

## Consequences
Trimming the moves before counting would change recorded answers for padded input; a change to
either side must keep the recorded suite passing.

## Where
- `crates/kchess-domain/src/records/games.rs`: `setup_draw_reason`, `repetition`
- `crates/kchess-domain/src/replay.rs`: `replay_setup`
- `crates/kchess-domain/tests/corpus/rules.rs`
