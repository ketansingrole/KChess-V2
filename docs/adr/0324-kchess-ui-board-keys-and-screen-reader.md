# 0324. The board takes the keys only by Tab, and a screen reader hears what it shows

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Pages that hold a board use the arrow keys themselves (to step through a game). If a click on
the board took the keys, the page would lose its arrows after every move played with the mouse.
A player who cannot see the board still needs what it shows: the last move as a player sees it
(the piece that went and the check it gives, not only two squares), the side to move, and what
is otherwise only seen, a hint's square and the moves its arrows tell. Highlight off is a visual
preference, but blindfold play hides the pieces from everyone. Small pictures of a board in a
list are named by what holds them.

## Decision
A press on the board prevents the default focus change, so the keys stay where they were, as a
button's press leaves them; Tab gives a board its keys, and then it takes the arrows, Enter,
Space and Escape and hands the rest on. Every board but a small picture (`preview`) takes the
keys and is a grid of squares a screen reader reads square by square, even one only looked at.
`spoken_summary` is its description and live region: the last move with its piece and check,
the side to move, and each kind of hint or spoken arrow once ("Hint g1–f3"). With Highlight off
the last move and check are still spoken (`shown_state` drops them only from the drawing); in
blindfold play the piece is not named, as the squares do not name theirs.

An arrow that tells the player a move carries what a screen reader hears
(`Arrow::spoken`: "Solution", "Hint"); a lesson's drawings and the engine's lines carry none,
being seen, not said.

## Consequences
The board must never take focus on a press. Anything drawn on the board that tells the player
what to play must be added to `spoken_summary`. A preview board has no keys and no description.

## Where
- `crates/kchess-ui-board/src/board/view.rs`: `spoken_summary`, `shown_state`, `on_pointer`, `render`, `render_squares`
- `crates/kchess-ui-board/src/board/keyboard.rs`: `CONTEXT`, `square_name`
- `crates/kchess-ui-board/src/board/state.rs`: `Arrow::spoken`, `Arrow::solution`, `Arrow::hint`
