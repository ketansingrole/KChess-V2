# 0309. The Studies page keeps each study's summary by its id, and lets go only of what is no longer listed or found

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A study's card shows a summary of it (final position, players, event) and the search reads its
name, players and event. Making a summary parses the study and plays it out, and every frame of
the page asks for each listed study's summary twice and searches it. Keying the kept summaries by
PGN hashed every study's moves twice a frame. The small boards pictured in the cards are kept
by position.

## Decision
`StudiesPage` keeps a `Kept` per study id, holding the summary, the search text and the PGN and
name they were made from; `StudiesPage::kept` makes them again only when the PGN or name
changed. `StudiesPage::let_go`, run when the library or the search changes, drops what is kept
for studies no longer in the library, and the pictures of studies the search no longer finds.
Pictures of found studies scrolled out of view are kept for when they come back. When the search
finds nothing, no pictures are drawn and none are let go, so they are there when the search
clears.

## Consequences
A lookup hashes only the id. A change must keep summaries out of the per-frame path and must not
let go of pictures on an empty search result. Memory grows with the library (at most
`MAX_STUDIES` studies) and with the positions found.

## Where
- `crates/kchess-page-studies/src/lib.rs`: `Kept`, `StudiesPage::kept`, `StudiesPage::let_go`
