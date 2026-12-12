# 0590. The title bar's update button stays out of a real-time game and keeps its right edge still

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The title bar shows a button when a newer KChess is out: it downloads the update, shows the
download's progress as "Updating N%", and then offers the restart that installs it. During a
real-time Lichess game the clock keeps running, so a button inviting a download or a restart
there competes with the game. The button's right edge is anchored in the title bar, so with
proportional figures its width, and its left edge, change with every percent of the download.

## Decision
- While a real-time game is on, the title bar shows no update button; the update waits in
  Settings → Updates until the game ends. `ButtonInputs` holds whether a live game is on, so the
  top bar is drawn again when it starts or ends.
- The button's label uses tabular figures (`widgets::tabular`), so "Updating N%" holds its width
  as the percent changes.

## Consequences
A new way to reach the update from the window's chrome must also stay hidden during a real-time
game. A label on the button that shows changing numbers must keep tabular figures.

## Where
- `apps/gpui/src/updates/view.rs`: `title_bar_button`, `ButtonInputs`
