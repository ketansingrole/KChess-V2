# 0664. The teams' wire types carry Lichess's units, numbering and meanings their names do not show

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The teams' contract types (`crates/kchess-contracts/src/types/teams.rs`) cross the wire between
the core and every frontend, and their field names are part of that wire. Several of their fields
carry a unit, a numbering or a Lichess meaning that the name and type do not show, and the teams
page labels, pages and sorts by them.

## Decision
The core fills the types with these meanings, and frontends rely on them.

- Times are Unix milliseconds: `TeamMember.joined_at` (when they joined),
  `TeamJoinRequest.date` (when they asked) and `TeamUpdate.date` (when it was sent).
- Pages count from 1: `TeamList.page` and `TeamUpdatePage.page` are the page answered, `pages`
  how many there are. `TeamList.total` is the number of teams over all pages, not on this one.
- `TeamList` is one page of a search's results, or of the most popular teams when the search is
  empty (`search_teams`).
- `TeamUpdatePage` holds the messages a team's leaders sent every member, from all the account's
  teams, newest first; `TeamUpdate.team` is the team it was sent to.
- `LichessTeam.leaders` are the leaders' names Lichess shows publicly; `LichessTeam.open` means
  anyone may join without a leader's approval.
- `TeamJoinRequest` is a player's request a leader reviews.
- `LichessTeam.joined` and `requested` are absent when the team was asked for without the
  account's login (0420).

## Consequences
A frontend must not treat `total` as the length of `teams`, nor show a time without converting
from milliseconds. A change to how the core reads Lichess's pager must keep pages counted from 1.

## Where
- `crates/kchess-contracts/src/types/teams.rs`: `LichessTeam`, `TeamList`, `TeamMember`,
  `TeamJoinRequest`, `TeamUpdate`, `TeamUpdatePage`
- `crates/kchess-core-lichess/src/lichess/teams.rs`: `search_teams`, `team_members`, `team_updates`
