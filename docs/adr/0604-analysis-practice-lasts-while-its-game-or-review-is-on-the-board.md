# 0604. Practice on the analysis board lasts while its game, or the review shown, is on the board

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The analysis board practises a reviewed game's mistakes in move order, as Lichess's "learn from
your mistakes" does, and answers each position through the same core call as Practice → Your
mistakes (`AnswerMistake`), so both schedule the drills alike. Practice is keyed by the review it
came from. Moves added after the end of the game change the main line's key but keep the game's
review shown, and so should keep its practice. While engine help is held back (a live Lichess
game, or Lichess not yet asked whether one is running) the review is only hidden: a practice
opened during the startup check, ended on the review alone, was gone.

## Decision
`check_practice` ends practice only when neither the main line's key (`mainline_key`) nor the
review shown (`review`) is the practised review's key. Answers go through `answer_mistake`
(`calls::AnswerMistake`), never a scheduling of the page's own.

## Consequences
A change to when a review is shown or hidden must keep a practice of the game on the board alive
while help is held back and after moves are added past the game's end. A change to how drills
are scheduled belongs in the core's `AnswerMistake`, which both pages share.

## Where
- `crates/kchess-page-analysis/src/practice.rs`: `check_practice`, `answer_mistake`
- `crates/kchess-page-analysis/src/review/data.rs`: `mainline_key`, `review`
- `crates/kchess-page-practice/src/mistakes.rs`
