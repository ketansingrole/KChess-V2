# 0316. The watched game's board follows the feed, and its move list never names a move Lichess has not

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess's TV feed sends each position as a FEN with the last move, but not the game's moves: those
come from Lichess's game export, which lags the feed. KChess fetches the export again with each
move until it lines up, and Lichess names the last moves of a game only a move later, so the list
can stop a ply or more short of the board. A game watched by its id gets no moves at all. The
feed's FEN carries no Crazyhouse pockets either.

## Decision
`Live::setup` gives a start and moves only once the export has lined up, and none for a variant
KChess does not play. `Live::behind` counts the plies on the board the list does not name yet, and
`Live::end` puts the live board one step past the last listed move when the board is ahead, so no
listed move stands for it; `behind_hint` says why the last moves are missing. `Live::redraw`
replays the moves for Crazyhouse to show the pockets, only once the replay's placement matches the
feed's, and otherwise shows no pockets rather than empty ones. `WatchPage::analyse` opens the moves
as a PGN only when the list reaches the board, and otherwise opens Lichess's export of the game,
which has the position; it opens the analysis board deferred, once the Watch page's update is over,
since leaving Watch tells the page it is hidden. `WatchPage::moves_retry` offers Try again when the
export failed, which fetches it now instead of with the next move; `moves_placeholder` says why the
list is empty.

## Consequences
The board can be a move ahead of the list; a change must keep the list from naming a move the export
has not given. Analyse in that state waits on Lichess's export rather than the moves shown.

## Where
- `crates/kchess-page-watch/src/live.rs`: `Live::setup`, `Live::behind`, `Live::end`, `Live::redraw`, `WatchPage::analyse`, `WatchPage::moves_retry`, `moves_placeholder`, `behind_hint`
- `crates/kchess-core-lichess/src/lichess/watch/spectator.rs`: `line_up_export`, `apply_line_up`
