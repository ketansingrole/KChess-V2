# 0239. An empty FEN header means the usual start, and a clock comment is read as Lichess writes it

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Some exports write `[FEN ""]` for a game that starts from its variant's usual position. Lichess
writes each move's clock as a `[%clk h:mm:ss]` comment, with up to three digits of a second after
a point.

## Decision
`setup_fen` treats an empty `FEN` header as none, so `starting_position` sets up the variant's
usual start. `comment_clock` reads the last `[%clk ...]` in a move's comments, and `clock_value`
takes hours of one to five digits, minutes and seconds of one or two, and at most three fraction
digits, ending in `]`.

## Consequences
An empty `FEN` header must not refuse a game. A clock with more than three fraction digits, or
without its closing `]`, is not read.

## Where
- `crates/kchess-domain/src/position.rs`: `setup_fen`, `starting_position`, `comment_clock`,
  `clock_value`, `reads_clock_times_to_the_millisecond`
