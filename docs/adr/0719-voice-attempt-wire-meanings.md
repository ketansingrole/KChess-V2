# 0719. A logged voice phrase's wire fields carry fixed meanings

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The voice history saves each spoken phrase (`VoiceAttemptInput`, `VoiceAttempt`) and later its
outcome (`VoiceUpdate`). The fields' doc comments were the wire schema's descriptions, and what
several of them hold is not in their names or types. The history is kept so a phrase can be read
again later against the position it was said in.

## Decision
- `VoiceWord` is one recognized word and the recognizer's confidence in it, from 0 to 1.
- In `VoiceAttemptInputFields`, `heard` is the recognizer's text as heard and `confidence` the
  average word confidence, 0 to 1.
- `parsed` is how KChess read the phrase: SAN choices joined by `|`, a square, or `confirm` or
  `cancel`.
- `expected` is what the player meant, when known: the square asked for, or the move they went on
  to play. `VoiceUpdateFields` sets a phrase's later `outcome` and this `expected` once known.
- `fen` is the position the phrase was said in, kept so the phrase can be parsed again later.
- `retry_of` names an earlier attempt at the same move or question that this one repeats.
- `VoiceAttempt` is a logged phrase: its `id` and time (`at`), then the phrase as saved.

## Consequences
A change to the code that fills or reads these fields keeps each meaning, or changes every reader
(the voice history page included) in the same change.

## Where
- `crates/kchess-contracts/src/types/voice.rs`: `VoiceWord`, `VoiceAttemptInputFields`,
  `VoiceAttempt`, `VoiceUpdateFields`
- `crates/kchess-ui-audio/src/voice/mod.rs`: `log`
- `crates/kchess-ui-audio/src/voice/moves.rs`
- `crates/kchess-page-settings/src/voice_history.rs`
