# 0746. An analysis is cached under its root position and its moves

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The same position reached by another move order is a different analysis, since repetitions differ
and the engine counts them only from the moves that led to the position.

## Decision
`analysis_context` keys an analysis by the root FEN and the moves joined, not by the final
position.

## Consequences
Do not key the cache by the final FEN alone: transpositions would share an analysis whose
repetition counts differ.

## Where
- `crates/kchess-domain/src/records/context.rs`: `analysis_context`
