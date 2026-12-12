# 0670. Dates are read and written in ECMAScript's date-time format, proleptic Gregorian, in years -9999 to 9999

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The timestamps KChess reads come from Lichess and Chess.com answers and from what KChess itself
wrote earlier, and the ones it writes are read back by the same code and compared with what a
JavaScript client writes. JavaScript's `Date.parse` and `toISOString` use ECMAScript's date-time
string format, a subset of ISO 8601: `YYYY-MM-DD`, optionally `T` (or a space) and
`HH:MM[:SS[.fraction]]`, then `Z` or an offset. `Date.parse` keeps a fraction's first three digits
and truncates the rest. `toISOString` writes a year outside 0 to 9999 as a sign and six digits
(`+010000`, `-000001`), and never writes `-000000`. Howard Hinnant's `days_from_civil` and
`civil_from_days` convert between proleptic Gregorian dates and day counts without loops, but
their arithmetic can overflow for day counts far outside any calendar year.

## Decision
- **One range.** Dates are proleptic Gregorian and lie in years -9999 to 9999 (`MIN_YEAR`,
  `MAX_YEAR`); anything outside is unreadable (`None`), whether read from text, a day count or a
  millisecond count.
- **Hinnant's algorithms, bounded first.** `days_from_civil` and `civil_from_days` are Hinnant's
  algorithms; `civil_from_days` checks the day count against that range before any arithmetic,
  so the arithmetic cannot overflow.
- **Read as `Date.parse` reads.** `parse_iso_millis` reads a date with an optional time (`T` or
  a space), seconds, a fraction of up to nine digits with only the first three kept, and an
  offset (`Z`, or a sign and `HH:MM` or `HHMM`); a date or time without an offset is read as UTC. The date
  part also takes `toISOString`'s expanded years. `day_number` reads a plain `YYYY-MM-DD` and
  nothing else.
- **Written as `toISOString` writes.** `iso_millis` writes `YYYY-MM-DDTHH:MM:SS.mmmZ`, with a sign
  and six digits for a year outside 0 to 9999, so what it writes reads back to the same
  millisecond.

## Consequences
A change to the parser or writer must keep the round trip (test `written_timestamps_read_back`)
and the text JavaScript writes readable. Widening the year range needs the overflow bound
checked again. A time without an offset is UTC here, where `Date.parse` would read a date-time
without one as local time.

## Where
- `crates/kchess-domain/src/calendar.rs`: `MIN_YEAR`, `MAX_YEAR`, `civil_from_days`, `days_from_civil`, `date`, `day_number`, `parse_iso_millis`, `iso_millis`
