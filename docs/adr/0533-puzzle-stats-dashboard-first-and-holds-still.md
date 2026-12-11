# 0533. Puzzle stats answer with the dashboard, fill in the rest beside it, and hold still while they load

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Puzzles → Lichess stats reads four things for the shown account at once: the profile, the rating
history, the puzzle dashboard for the chosen period and the Storm results. The themes and the
first-try and performance figures come from the dashboard; the others only add beside it. When
the rating chart was drawn only once the history came, the card grew by the chart's height and
pushed the themes card under it down. A stat tile without a line under its number was shorter
than its neighbours. A theme tried once or twice says little about strength, yet sorted by
performance it would land at the top or bottom of the list.

## Decision
`PuzzleStats::load` settles the page's loading state on the dashboard's reply alone: its failure
is the page's error, and a failure of the profile, history or Storm read only leaves that part
empty and is logged. The chart's place is `CHART_HEIGHT` tall whether the history is loading,
missing or drawn, and the rating tile draws a blank line where there is no recent progress, in a
row that stretches its tiles. Sorted weakest or strongest first, the themes leave out those with
fewer than `MIN_ATTEMPTS_TO_RANK` attempts; Most played keeps them all.

## Consequences
A change that settles the page on another read can show an error or an empty page while the
dashboard has answered. A change that sizes the chart's place by its content, or drops the blank
line, brings back the jump as the answers arrive. Themes with one or two attempts show only under
Most played.

## Where
- `crates/kchess-page-puzzles/src/stats.rs`: `PuzzleStats::load`, `CHART_HEIGHT`, `PuzzleStats::render_chart_card`, `PuzzleStats::render_stats`, `MIN_ATTEMPTS_TO_RANK`, `theme_rows`
