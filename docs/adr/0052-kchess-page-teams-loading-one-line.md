# 0052. The account's teams load as one line, the height of their empty state

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
While the account's teams loaded, two placeholder rows stood in for them; when they turned into "You’re not in a team yet", Messages and the search below moved up 42px (Windows Stress, 2026-12-03).

## Decision
The account's teams card shows a single `widgets::loading` line while loading, the height of the one-line empty state.

## Consequences
The loading state must keep the empty state's height, or the content under it jumps when the answer comes.

## Where
- `crates/kchess-page-teams/src/lib.rs`: the account's teams card (`teams-mine-loading`)
