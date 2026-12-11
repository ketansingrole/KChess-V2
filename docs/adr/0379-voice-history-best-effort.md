# 0379. The voice history is saved best effort and never disturbs play

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The voice history (`SaveVoiceAttempt`, `UpdateVoiceAttempt`) is a study aid kept only when
Settings ask for it. A retry names the attempt it repeats, whose id may not be known yet.

## Decision
`log` saves on its own task and returns a shared `Entry` for the saved id; the task is spawned
even when nothing awaits the entry, so the attempt is saved regardless. A failed save or update
is written to the log as a warning and yields no id; play goes on. `amend` skips an entry that
was never saved.

## Consequences
No caller may wait on the history before acting on a phrase, nor show its failures to the player.

## Where
- `crates/kchess-ui-audio/src/voice/mod.rs`: `log`
- `crates/kchess-ui-audio/src/voice/mod.rs`: `amend`
