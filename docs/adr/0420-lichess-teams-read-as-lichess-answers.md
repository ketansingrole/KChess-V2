# 0420. Teams are read as Lichess answers them: logins where Lichess requires them, both leader fields, at most 5,000 members

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess answers about teams differ by who asks and by the age of the answer:
- It lists the teams a player is in (`GET /api/team/of/{username}`) only to signed-in apps.
- A team's `joined` and `requested` fields say whether the account is in it or asked to join
  only when the team was asked for with that account's login; asked anonymously they mean
  nothing.
- It lists a private team's members (`GET /api/team/{id}/users`) only to its members, and sends
  at most 5,000 members of any team, the latest to join first.
- Older answers name the first leader in a single `leader` field rather than in `leaders`.

## Decision
`teams_of` asks with the player's own login when KChess has one, and asks anonymously when that
login is rejected (`Lichess::as_owner`). `team` and `team_members` ask with the account's login
when it has one (`Lichess::optional_login`). `RawTeam::read` takes whether the answer was signed
and reports `joined` and `requested` only then (`None` otherwise). It reads both `leader` and
`leaders`, putting the single leader first unless `leaders` already names them.
`TEAM_MEMBERS` is 5,000, the most Lichess sends, and bounds the member records read.

## Consequences
A team read anonymously shows no membership state rather than a false "not a member". Raising
`TEAM_MEMBERS` gains nothing unless Lichess sends more. Dropping the `leader` field loses the
leader of teams Lichess still answers in the older shape.

## Where
- `crates/kchess-core-lichess/src/lichess/teams.rs`: `RawTeam`, `RawTeam::read`, `teams_of`,
  `team`, `team_members`, `TEAM_MEMBERS`
- `crates/kchess-contracts/src/types/teams.rs`: `LichessTeam` (`joined` and `requested` are absent
  when the team was asked for without the account's login; `requested` means it waits for a
  leader's approval)
