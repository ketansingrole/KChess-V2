# 0448. The status banner keeps its height, and the turn line is a plain line that holds still

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The status banner sits above a game's move list, and the player clicks moves under it.
- Stepping back through the moves once showed a banner ("Earlier position") whose taller surface
  pushed the move list down, so the next click landed on another move.
- In a full panel the banner was squeezed: a plain line lost 4 px against a turn's text that a
  Back to game button kept, and the moves under it jumped.
- A connection's detail squeezed beside its actions stood one word to a line, 439 px high, and
  pushed its own buttons out of the panel.
- A result banner easing in, if its height grew with it, would move what is under it more than
  once. A banner that comes back every few seconds (a puzzle's) would be slowed by an entrance.
- The board already announces whose turn it is.

## Decision
- Whose turn it is, and an earlier position being looked at (`StatusBanner::reviewing`, with Back
  to game at its end), go on a plain line (`StatusBanner::turn`): no surface or icon, a fixed
  24 px high, its title cut short rather than wrapped.
- The banner never shrinks (`flex_none`) in its panel.
- A banner with a surface wraps its actions under its text when the two do not fit side by side,
  keeping its text at least 160 px wide.
- `StatusBanner::enter` fades and slides the banner in once per title, for a game's result only;
  its height is there from the first frame, so only its own surface eases in. It is at rest with
  motion reduced.
- `StatusBanner::announce` puts the title in a live region, for results and feedback, not for the
  turn line.
- On the Over the board page the board says whose turn it is (the last move, the clocks, and its
  description for a screen reader), so the turn line speaks only for a check or a paused clock
  (`turn_detail`). With nothing to say, an empty 24 px line holds its place, so an earlier
  position or a check takes it without pushing the moves under the pointer down
  (`LocalPage::render_panel`).
- On Play on Lichess the turn line (`turn_line`) is shown only while the game is on; once it is
  not, the end banner (`end_banner`) shows the game's end, entering once (`StatusBanner::enter`),
  or a dropped connection, whose banner never enters and holds still.

## Consequences
A change to the banner must keep the plain line's height independent of its text and its button,
and keep the banner from shrinking, or the move list moves under the pointer. Turn lines must not
announce, or a screen reader says the turn twice.

## Where
- `crates/kchess-ui/src/widgets/status.rs`: `StatusBanner`, `StatusBanner::turn`,
  `StatusBanner::reviewing`, `StatusBanner::enter`, `StatusBanner::announce`, `BANNER_ENTER`
- `crates/kchess-page-local/src/draw.rs`: `LocalPage::status_banner`, `LocalPage::render_panel`, `turn_detail`
- `crates/kchess-page-online/src/game/panel.rs`: `turn_line`, `end_banner`, `OnlinePage::game_panel`
