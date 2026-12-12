# 0610. Voice history ranks equal mishearings newest first, in the order the log is read

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Settings → Voice input → Voice history shows the phrases voice input most often misheard, paired
with the move the player meant. Several pairs can share a count. The core lists the voice log
newest first (`voice_history` in the store, `ORDER BY id DESC`).

## Decision
`mishearings` groups the missed phrases in the order the entries come and sorts the groups by
count with a stable sort, so among equal counts the pair heard most recently comes first.

## Consequences
The sort must stay stable, and the core must keep answering the log newest first; either change
reorders equal pairs by something other than recency.

## Where
- `crates/kchess-page-settings/src/voice_history.rs`: `mishearings`
- `crates/kchess-core-store/src/store/voice_log.rs`: `voice_history`, `tests::attempts_are_saved_corrected_and_listed_newest_first`
