# 0389. A mistake drill counts as learned after three right answers in a row, when its next wait reaches four days

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The core schedules each drill again when it is answered: a right answer doubles the wait (one day
after the first, then two, four, up to 30 days), and a wrong one brings the drill back in ten
minutes and resets its streak. The mistakes trainer shows how many drills are still learning and
how many are learned, but the core keeps no such state: only each drill's streak and due time.

## Decision
The trainer calls a drill learned once its streak reaches `LEARNED_STREAK` (3): three right answers
in a row, after which the next wait is four days or more. Anything less is still learning.

## Consequences
`LEARNED_STREAK` mirrors the waits in `answer_mistake`. A change to that schedule must move the
threshold with it, or the Learned count stops meaning "next due in four days or more".

## Where
- `crates/kchess-page-practice/src/mistakes.rs`: `LEARNED_STREAK`, `Mistakes::render_home`
- `crates/kchess-core-store/src/store/library.rs`: `answer_mistake`
