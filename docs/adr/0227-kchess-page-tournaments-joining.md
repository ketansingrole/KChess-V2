# 0227. A tournament is joined only when Lichess would accept it, with the account's battle team, and a failure is a notification

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Lichess lets only a team battle's teams play it, and keeps the team of an account that joined
before. Lichess refuses a first join of a team battle that names no team ("Missing team"). A join
or leave is answered by Lichess after a while; a login without the permission is asked to connect
again. The event's own view shows no failure of these actions.

## Decision
- `open_to_join` offers Join only for an event KChess can play, open to the account (or nothing
  says it is not), and not a team battle the account never joined and is in none of the teams of
  (`needs_battle_team`).
- `battle_team` joins with the chosen one of the account's battle teams (`TeamBattle::join_with`),
  or the first.
- `TournamentsPage::act` runs one join or leave at a time: a reply asking to reconnect shows
  `TournamentsPage::reconnect_notice`, and a failure, logged by `settle_reply`, is said in a
  notification.
- A team battle's teams that fail to load leave the teams card silent; the standings still show
  (`TournamentsPage::load_teams`).

## Consequences
A join Lichess would refuse is not offered rather than tried. Any new action on an event reports
its failure in a notification too.

## Where
- `crates/kchess-page-tournaments/src/lib.rs`: `open_to_join`, `needs_battle_team`, `battle_team`, `TournamentsPage::may_join`, `TournamentsPage::join`, `TournamentsPage::act`, `TournamentsPage::reconnect_notice`, `TournamentsPage::load_teams`
- `crates/kchess-core-lichess/src/lichess/tournaments/event.rs`: `join_tournament`, which sends
  the team only for an arena, `pairMeAsap` for an arena, and the password only when given
