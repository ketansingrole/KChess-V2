# 0557. An event's edition is its games no 60-day gap separates, and performance follows FIDE's table

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A game database names an event only by its `Event` header, and the same name returns every year
(a yearly open, a national championship), so the games under one name are several tournaments.
A single edition rarely pauses for long: the longest pause a single event takes, a month between
a team league's rounds included, is well under two months, while the next year's edition is
far beyond that. Dates come from PGN headers, where the month or day is often unknown (`??`).

A tournament table shows each player's FIDE performance rating. FIDE defines it through the
rating difference for each score percentage, its Rating Regulations' table 8.1a, which gives
the differences from 50% to 100% in steps of 1%; below 50% they are the same, negative.

## Decision
- Games of one event name more than `EDITION_GAP` (60) days apart belong to different editions.
  The edition of a chosen game is the run of dated games that no longer gap separates from it;
  the undated games are an edition of their own.
- Gaps are measured on a day number (`day`) that is close enough to the calendar to measure gaps
  of weeks: every month counts 31 days, and an unknown month or day counts as its first. A date
  with an unknown year has no day number.
- The performance rating is the average rating of the rated opponents, rounded, plus the
  difference `FIDE_RATING_DIFFERENCES` gives for the score, rounded to a whole percent (negated
  below 50%). Only games against a rated opponent count towards it; a player with none has no
  performance.
- At most `MOST_SCANNED` (100,000) games of one event name are read to find an edition: a name that
  common ("Rated Blitz game", "Casual game") names no tournament, and the report refuses it. An
  edition of more than `MOST_GAMES` (5,000) games is refused too.
- An edition's games are ordered by date, then by round, compared as dot-separated numbers ("2.10"
  after "2.9", a round that is no number last), then by id. Its players are numbered by first
  appearance, each with the first rating a game gives them, then placed as the standings rank them.
  Its first and last dates are those of games whose year is known.

## Consequences
A change of `EDITION_GAP` must still sit above the longest pause within one edition and below
the gap to the next year's. `day` is not a calendar and must not be used to show or compare
dates beyond measuring such gaps. `FIDE_RATING_DIFFERENCES` must match FIDE's table 8.1a; a
change to FIDE's regulations is a change to that table.

## Where
- `crates/kchess-domain/src/gamedb/standings.rs`: `EDITION_GAP`, `day`, `edition`,
  `FIDE_RATING_DIFFERENCES`, `performance`, `standings`
- `crates/kchess-core-gamedb/src/gamedb/event.rs`: `MOST_SCANNED`, `MOST_GAMES`, `round_key`, `report`
