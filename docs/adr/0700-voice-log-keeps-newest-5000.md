# 0700. The voice log keeps its newest 5,000 entries

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The voice log records what voice input heard and what came of it, so a player can see which
words it mishears. It grows with every phrase spoken while Settings ask for it.

## Decision
Each save drops the oldest entries beyond `MAX_ENTRIES` (5,000): enough to study, small enough
never to matter on disk. The export (`voice_history_document`) holds the same entries.

## Consequences
Older attempts are lost without notice once the log is full. A larger limit grows the profile
and the export.

## Where
- `crates/kchess-core-store/src/store/voice_log.rs`: `MAX_ENTRIES`, `save_voice_attempt`,
  `voice_history_document`, `tests::the_log_keeps_only_the_newest_entries`
