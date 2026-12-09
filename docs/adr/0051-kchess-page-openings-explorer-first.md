# 0051. An opening's explorer comes before its description and popularity

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The description and the popularity chart come from the web after each move. Above the explorer, they pushed the next move you were about to click down as they arrived, and up again at the next move.

## Decision
The line's detail column puts the explorer first, then the popularity chart and the description.

## Consequences
Anything that loads after each move goes below the explorer, so the moves stay where the pointer is.

## Where
- `crates/kchess-page-openings/src/draw.rs`: the line's detail column (`opening-more`)
