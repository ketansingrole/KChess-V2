# 0161. Lesson moves are UCI with castling written as the king taking its rook

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A castling move can be written in UCI as the king's two-square move (`e1g1`) or as the king taking
its own rook (`e1h1`). `rules::make_uci` writes the second. Lesson lines in
`crates/kchess-domain/data/lessons.json` are compared with the moves played as text, and the
frontend keeps the moves it sends back to `status`.

## Decision
`try_move` answers the accepted move in normalized form (`Verdict::uci`: castling as the king to its
rook's square), and the frontend plays and keeps that string. `step_problems` refuses a line move
that is legal but not written the way `rules::make_uci` writes it, so lesson data writes castling as
`e1h1`.

## Consequences
Lesson data written with `e1g1`-style castling fails `every_course_step_can_be_completed`. A
frontend that keeps the move as the player dragged it, rather than `Verdict::uci`, would stop
matching scripted lines after castling.

## Where
- `crates/kchess-domain/src/training/lessons.rs`: `Verdict`, `try_move`, `step_problems`
- `crates/kchess-domain/src/rules.rs`: `make_uci`
- `crates/kchess-page-practice/src/lesson.rs`
