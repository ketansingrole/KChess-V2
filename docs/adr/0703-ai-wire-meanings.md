# 0703. An AI explanation request names the move played and the engine's lines around it, and the ChatGPT connection's empty fields have a meaning

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The AI contract types (`crates/kchess-contracts/src/types/ai.rs`) cross the wire between the
core and every frontend, so their field names cannot change. Several fields carry a meaning for
`null`, an empty list or a pairing with another field that name and type do not show, and the
core (`crates/kchess-core/src/facade/ai.rs`) and the pages rely on it.

## Decision
- `AiConnection` is the ChatGPT connection, with the model and effort every AI feature uses.
  `email` is `null` when no account is signed in; `model` is `null` for the account's first
  model. `effort_refused` says the chosen model refused the effort, so requests leave it out; a
  change of model or effort clears it.
- `AiModel` is a model on offer as the picker shows it; `AiModelList` is the models the account
  may use, or the `AiProblem` that kept them from being listed. `AiExplanation` is the
  explanation's text, or the `AiProblem` why there is none.
- `AiRequestFields` is what `aiExplain` is asked to explain. `played` is the move played, in UCI:
  `move` and `wrong` need it. `moves` is the line from `fen`, a puzzle's solution. `best` is the
  engine's line instead of `played`, and `refutation` its reply to `played`. `mate_before` and
  `mate_after` are the moves to mate before and after `played`, when there was one.

## Consequences
A change to the code that fills or reads these types keeps each meaning, or changes every reader
in the same change. The wire schema no longer carries these as field descriptions; this record
does.

## Where
- `crates/kchess-contracts/src/types/ai.rs`: `AiConnection`, `AiModel`, `AiModelList`,
  `AiRequestFields`, `AiExplanation`
- `crates/kchess-core/src/facade/ai.rs`
