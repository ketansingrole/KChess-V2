# 0530. The rating speeds chart colours each speed by a fixed slot, offers ranges by rating source, and keeps its height in every state

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
- The Players page's rating history draws one line per speed, and chips show or hide each. If a
  line's colour followed its rank among the shown speeds, hiding one speed would recolour the
  others.
- The validated categorical palette (`categorical`) has eight colours; more than eight lines
  cannot stay apart.
- Lichess ratings change game by game, so a month is a useful range. FIDE publishes ratings once
  a month in its rating lists, so a FIDE card's shortest useful range is a year. FIDE's standard
  rating is classical chess.
- The card once held "No rated games yet" in one line while the history loaded, then grew by the
  chart's height and pushed the cards under it down.
- `rows` walks each speed's points with a cursor, so it relies on points coming oldest first, at
  UTC midnight in milliseconds (`series_points`).

## Decision
- Colour follows the speed, never its rank: `FIXED_SLOT_KEYS` gives bullet, blitz, rapid,
  classical, correspondence, ultraBullet and chess960 slots 1 to 7, and each keeps its slot when
  others are hidden. Of the other variants only the most played is drawn, in `VARIANT_SLOT` (8).
  A FIDE standard line takes classical's colour (`slot_key`).
- Lichess players get 1M, 3M, 1Y and All (`LICHESS`); FIDE players get 1Y, 5Y and All (`FIDE`).
- Every state of the chart's place (loading, nothing to chart, a retry, too few points, the
  chart) is `CHART_HEIGHT` high.

## Consequences
Adding a speed to `FIXED_SLOT_KEYS` must keep it within seven fixed slots plus the variant slot,
or two lines share a colour. A new state of the card must take `CHART_HEIGHT`, or the page moves
when the history arrives. Rating points must stay sorted oldest first for `rows` to carry each
rating forward correctly.

## Where
- `crates/kchess-page-players/src/rating_speeds.rs`: `FIXED_SLOT_KEYS`, `VARIANT_SLOT`, `speeds`,
  `slot_key`, `LICHESS`, `FIDE`, `rows`, `CHART_HEIGHT`, `RatingSpeeds::render`
- `crates/kchess-ui/src/theme.rs`: `categorical`
- `crates/kchess-ui-data/src/rating_history.rs`: `series_points`
