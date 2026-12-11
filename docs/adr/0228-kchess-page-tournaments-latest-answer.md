# 0228. Tournaments shows only the latest answer to each of its reads

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Tournaments reads the schedule, the tournaments the core keeps as joined, the open event, a
finished arena's results and a team battle's teams, and any of them can be asked again before
the last answer arrives: on an account switch, a join, a page change or a timer. Once a read of
the joined tournaments asked before a join answered after the one the join started, and Join
stayed. Each opened tournament's epoch counts from 1, so a turn alone cannot tell an answer about
a tournament closed since from one about the tournament now open. The core forgets an arena that
is over or that the account left.

## Decision
- The schedule's `loading` turn drops an answer to an earlier request (another account's): the
  later refresh owns the list and its spinner.
- The joined tournaments are a `Live` read again whenever another window or the core changes
  them, which shows only its newest read, and again after every read of the open event.
- An answer about the open event, its results or its teams is kept only when its turn
  (`epoch`, `results_reads`, `teams_reads`) is current and it names the system and id still open.

## Consequences
A new read of the page carries its own turn and checks the tournament it was about. An answer
that arrives late is dropped, never merged.

## Where
- `crates/kchess-page-tournaments/src/lib.rs`: `TournamentsPage`, `TournamentsPage::refresh`, `TournamentsPage::load_event`, `TournamentsPage::load_results`, `TournamentsPage::load_teams`
- `crates/kchess-ui-app/src/live.rs`: `Live`
