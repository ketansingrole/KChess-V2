# 0529. A Lichess rating history point is a UTC day whose month counts from 0

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess sends a rating history as `[year, month, day, rating]` per point, with months counted from
0 (January is 0), as JavaScript's `Date` does. The point is the day's last rating, with no time of
day.

## Decision
`point_of` reads a point by adding 1 to its month, and places it at the UTC midnight that starts
that day (`utc_midnight_millis`). A point whose month is out of range (12 or more) is dropped, not
moved into the next year.

## Consequences
Points rebuilt from games (`rating_series`) must use the same 0-based month, or they land a month
late on the chart. The test `lichess_points_are_utc_days_with_months_from_zero` holds both the
month offset and the UTC day.

A FIDE rating history (`FideRatingPoint.month`, 1 for January) is turned into the same points by
`fide_series`, which subtracts 1 from the month and places each rating on the first of its month.

## Where
- `crates/kchess-ui-data/src/rating_history.rs`: `point_of`, `utc_midnight_millis`
- `crates/kchess-domain/src/records/ratings.rs`: `RatingSeries`, `rating_series`
- `crates/kchess-page-players/src/fide.rs`: `fide_series`
