# 0103. A Lichess path segment that is `.` or `..` is sent as the literal text `%2E`

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
`.` and `..`, also when percent-encoded as `%2e`, are dot segments that URL parsing resolves.
Ids that come from a Lichess response are put into request paths, so such an id could send an
authorized request to another path.

## Decision
`path_segment` percent-encodes every byte outside the unreserved set, and turns `.` and `..`
into `%252E` per dot: the literal text `%2E`, which names nothing.

## Consequences
Every username or id placed into a Lichess path goes through `path_segment`. The test
`path_segments_are_encoded` holds the dot-segment case.

## Where
- `crates/kchess-core-lichess/src/lichess/accounts/mod.rs`: `path_segment`
