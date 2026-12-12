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

Every game page's root is a board surface (`surface::keys`): a left click anywhere in it gives the
keys back to the page in the capture phase (`TakesKeys::takes_keys`), before a text field such as
the move box takes them for itself, as a click outside a text field does in a browser. With no
text field holding the keys, the arrows, Home and End step through the moves. The mouse wheel over
the board's column steps through the moves too (`surface::wheel`), as on Lichess; the analysis
board steps its tree with the same wheel. F turns the board through the app's keymap
(`FlipBoard`, bound outside text inputs), so every page that turns its board handles that action
rather than binding F itself.

The wheel is gathered in `Wheel` until it has turned 40 pixels (`Wheel::PIXELS_PER_MOVE`), then
steps one move and starts again. As on Lichess, turning the wheel towards the player (a positive
`deltaY` in a browser) moves on and away from them moves back; a scroll that is more sideways than
vertical is left alone. The arrows step one ply, Up and Home go to the start, Down and End to the
last move (`navigate`).

## Consequences
The board must never take focus on a press. Anything drawn on the board that tells the player
what to play must be added to `spoken_summary`. A preview board has no keys and no description.

A page with a board answers `FlipBoard`; a new game page wraps its root in `surface::keys` and its
board column in `surface::wheel` rather than handling the keys or wheel itself.

## Where
- `crates/kchess-ui-board/src/board/view.rs`: `spoken_summary`, `shown_state`, `on_pointer`, `render`, `render_squares`
- `crates/kchess-ui-board/src/board/keyboard.rs`: `CONTEXT`, `square_name`
- `crates/kchess-ui-board/src/board/state.rs`: `Arrow::spoken`, `Arrow::solution`, `Arrow::hint`
- `crates/kchess-ui-board/src/game/surface.rs`: `TakesKeys`, `keys`, `wheel`, `Steps`
- `apps/gpui/src/menu.rs`: the `FlipBoard` key binding
- `crates/kchess-ui-board/src/game/view.rs`: `Wheel`, `Wheel::turn`, `navigate`, `Way`
