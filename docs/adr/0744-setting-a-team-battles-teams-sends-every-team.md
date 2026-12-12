# 0744. Setting a team battle's teams sends every team

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Lichess's team-battle update replaces the battle's team list: a team left out of the request leaves
the battle. [0090](0090-lichess-sim-follows-lila.md) records how the stand-in follows Lichess's
tournaments.

## Decision
`update_team_battle` sends the full list of teams (joined with commas) together with the number of
leaders of each team that score (`nbLeaders`).

## Consequences
Callers pass every team the battle should keep, not only the ones that change.

## Where
- `crates/kchess-core-lichess/src/lichess/tournaments/team_battle.rs`: `update_team_battle`
- `crates/kchess-core/src/facade/tournaments.rs`: `update_team_battle`
