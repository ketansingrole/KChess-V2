# 0327. The History list borrows the played games and caches each game's outcome by revision

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The History page's list, its filters' counts and its pages each ask for every played game, and
every game's outcome, on every frame. Copying the played games to build the list was measured at
half the cost of drawing the page with 500 games of history, and working out each game's outcome
again on every frame repeats work that only changes when the played games change.

## Decision
`HistoryPage::all_games` returns references into the played games (`Vec<&PlayedGame>`), never
copies. `HistoryPage::outcome_of` keeps each game's outcome by id in `HistoryPage::outcomes`,
tagged with the played games' revision, and starts over when the revision changes. Each game's
opening is kept likewise in `HistoryPage::openings`, keyed by id and move count.

`HistoryPage::render_row` reads its game in place and copies none of it; the row's actions
(`GameMenu`) carry only the game's id and find the game by it when chosen. Before, four copies of
each listed game's moves were made on every frame.

## Consequences
Code that lists games clones only the game it opens or exports. Anything that changes the played
games must bump their revision, or the list keeps showing outcomes from before the change.

## Where
- `crates/kchess-page-history/src/lib.rs`: `HistoryPage::all_games`
- `crates/kchess-page-history/src/lib.rs`: `HistoryPage::outcome_of`
- `crates/kchess-page-history/src/lib.rs`: `HistoryPage::opening`
- `crates/kchess-ui-app/src/played.rs`: `revision`
- `crates/kchess-page-history/src/list.rs`: `HistoryPage::render_row`, `GameMenu`
