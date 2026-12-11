# 0528. The rating history card keeps its height whether or not it has points

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The rating history card (Home's Lichess activity, and Players) fills in as the history arrives,
and a speed or period can have no points at all. The card once grew by the chart's height when the
history came, and shrank again when a speed or period with no points was chosen, so everything
under it moved. The line under the heading that says the rating now and its change over the
period likewise only exists with two points or more.

## Decision
- The chart's place is always `CHART_HEIGHT` (240 px) high: it holds the chart with two points or
  more, and an empty state ("No rating points") otherwise.
- The change line under the heading is always 18 px high, empty without points, so the heading's
  row is one height as points come and go.

## Consequences
A change to the card must keep both heights independent of whether there are points, or the card
and what is under it jump as the history loads and as the speed or period changes.

## Where
- `crates/kchess-ui-data/src/rating_history.rs`: `RatingHistory` (its `Render`), `CHART_HEIGHT`,
  `change_line`
