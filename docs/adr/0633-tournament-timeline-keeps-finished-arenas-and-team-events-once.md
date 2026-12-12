# 0633. The tournament timeline keeps recently finished arenas, lists a team's arena once and names a failing team once

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Lichess's arena list (`/api/tournament`) answers in three groups: started, created and recently
finished. A signed-in account's teams add arenas and Swiss events of their own. Some of those
arenas are also in the public list. A team's events come from two reads, its Swiss events and its
arenas, and either can fail.

## Decision
- The timeline lists all three of Lichess's groups. Recently finished arenas stay in the list for
  context, and the page shows them faded. Only a team's events that are not finished are added.
- An arena that is both in the public list and in a team's list is listed once, as the team's
  (with its `team` set).
- A team whose events cannot be read adds one problem line. If its Swiss list failed, a failed
  arena list adds no second line for that team. The other teams still load.
- The timeline reads the events of only the first `TIMELINE_TEAMS` (eight) teams Lichess
  lists, one request at a time as Lichess asks. Later teams are not read, and the timeline does
  not mention them.

## Consequences
A change to the timeline must not drop the finished group, list an arena twice, or name a team in
two problem lines.

## Where
- `crates/kchess-core-lichess/src/lichess/tournaments/list.rs`: `tournaments`, `team_events`,
  `TIMELINE_TEAMS`
