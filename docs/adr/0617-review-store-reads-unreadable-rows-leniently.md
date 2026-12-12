# 0617. A stored review that cannot be read reads as none, and a summary that cannot be read is worked out again

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The `reviews` table keeps each review as JSON text (`data`) beside its summary (`summary`, the
accuracy and counts the game list shows). A row can hold text that does not read as a review or
as a summary: damaged, or written by a release whose shape this one does not know. Refusing such
a row would block the review of that game for good, since every later write first reads what is
stored to decide which review to keep.

## Decision
- `read_stored` logs a `data` that does not parse and answers none, as if no review were stored.
  The next review written for that key replaces the row (`write_review` upserts on `key`).
- A `summary` that does not parse reads as missing; `write_review` works it out again from the
  review (`summarize_stored`) when it keeps the stored one.
- `review_summaries` skips a game whose summary does not read and logs it, so the other games'
  summaries still reach the game list.

## Consequences
A damaged row loses only its own review, and only until the game is reviewed again. A change that
turns a parse failure into an error makes one damaged row stop every write for that key.

## Where
- `crates/kchess-core-store/src/store/reviews.rs`: `read_stored`, `parse_logged`, `write_review`,
  `review_summaries`
