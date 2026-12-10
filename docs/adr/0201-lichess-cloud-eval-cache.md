# 0201. A cloud evaluation is cached for ten minutes, a missing one too, and keeps only its legal moves

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Lichess's cloud evaluation (`/api/cloud-eval`) answers only for positions someone analysed deeply
on Lichess before; for any other it answers 404. The analysis board asks for it on every position
it shows, so the same positions, and the same unknown ones, are asked again and again. Lichess can
send both `cp` and `mate` for a line, and a line's moves are not guaranteed to be legal from the
position.

## Decision
- `CloudCache` keeps an answer for ten minutes (`CLOUD_TTL`), at most the 500 most recently used
  (`CLOUD_MAX`), keyed by the number of lines and the FEN. A 404 is remembered as `None`, so an
  unknown position is not asked again soon. `CloudCache::clear` forgets everything when the core
  resets Lichess (`lichess.reset`, when the core closes).
- `cloud_eval` keeps each line's moves only as far as they are legal from the position (at most
  30); a line whose first move is illegal is dropped. When a line carries both scores, `cp` wins
  and `mate` is left out.
- `decode_cloud` refuses an answer with more than five lines, a line without a score or a line
  with more than 2000 characters of moves.

## Consequences
An evaluation Lichess gains within ten minutes is not seen until the entry expires. A change to
the cache key must keep the line count in it: the same position asked for more lines is a
different answer.

## Where
- `crates/kchess-core-lichess/src/lichess/lookups.rs`: `CloudCache`, `cloud_eval`, `decode_cloud`
