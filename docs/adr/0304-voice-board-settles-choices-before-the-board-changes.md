# 0304. A voice board records what was heard and the move then meant, and settles a waiting choice before the board changes

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A spoken move on a board is played at once when it is clear (unless Settings ask to confirm
moves); an unsure or ambiguous one waits for "confirm", its number, or the move said again. A
page's own commands ("take back", "back") are tried before any move. Each phrase goes to the
voice history with what came of it. Pairing what was heard with the move the player then made
where it was said shows where recognition goes wrong, so the history needs both.

When the board changes (a move, a takeback, the position shown), `VoiceMoves::sync` abandons any
choice still waiting and clears the bar's feedback. A command or a chosen move changes the board
right after the phrase is handled, so a choice still waiting at that point would be recorded as
abandoned, and the feedback the command or move just set would be wiped.

## Decision
`VoiceMoves` keeps the phrases said in the current position and the line that led to it; when
the line grows by exactly one move, `VoiceMoves::learn` amends each of those entries with that
move as the one meant. A page command drops a waiting choice before it sets its own feedback,
and `VoiceMoves::choose` settles the waiting choice with its real outcome (played, confirmed,
picked) before it returns the move to play, so `sync` finds nothing waiting when the board then
changes.

## Consequences
Anything that changes the board after a phrase must settle or drop the waiting choice first, or
the history records it as abandoned and the answer on screen disappears. A line that grows by
more than one move, or changes otherwise, teaches the history nothing.

## Where
- `crates/kchess-ui-audio/src/voice/moves.rs`: `VoiceMoves::phrase`, `VoiceMoves::choose`,
  `VoiceMoves::sync`, `VoiceMoves::learn`
