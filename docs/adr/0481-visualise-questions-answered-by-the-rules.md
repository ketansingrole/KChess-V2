# 0481. A Visualise round's moves come from a real game, and its question has one answer by the rules

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Visualise shows a few moves of a real game as text, not played on the board, then asks one
question on the position they lead to. A question that could have two right answers, or none,
would mark a player wrong for seeing the position correctly.

## Decision
The moves of a round are a stretch of a game; the question and its answer come from the rules
applied to the position after them, never from stored data.
- `ask` refuses moves that are not each legal where they are played, so a round always replays.
- A `Question::Where` is asked only about a piece the moves moved that is the only one of its
  colour and kind on the board. `Question::answer` falls back to a1 for it only as a stand-in
  that is never reached.
- A `Question::Attacks` is asked only about a square that is empty or holds the other side's
  piece.
- A `Question::On` offers four choices: the answer, then as the likeliest mistakes what stood on
  the square before the moves and what the moves took through it, then empty, then pieces the
  draws pick. `Question::Where` offers no choices: its square is picked on the board.

## Consequences
A new kind of question must keep exactly one right answer in every position it is asked of, and
`Question::answer` must stay the only place answers are worked out. The fallback square in
`Question::answer` is wrong for a `Where` asked of a piece that is absent or not unique; only
`ask` keeps that from happening.

## Where
- `crates/kchess-domain/src/training/visualise.rs`: `ask`, `piece_choices`, `Question::answer`,
  `Round::choices`
- `crates/kchess-page-practice/src/visualise.rs`: the page that asks a round
