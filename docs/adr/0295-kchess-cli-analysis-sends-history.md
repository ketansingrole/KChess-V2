# 0295. kchess-cli sends a game's moves to the engine with their starting position, and a variant's to Fairy-Stockfish

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The engine counts repetitions only from the moves that led to a position: a FEN alone loses
them. Stockfish plays standard chess and Chess960 only; the other variants (Crazyhouse, Atomic,
King of the Hill, …) are analysed by the bundled Fairy-Stockfish, and their moves (a Crazyhouse
drop such as `P@e3`) cannot be read by standard chess's rules.

## Decision
`analysis_request` (used by `analyze`, `opening`, `position` and `explore`) reads a FEN,
`startpos`, SAN moves or a PGN. Moves are sent as `root_fen` and `moves` with the position they
reach, so repetitions count; a FEN is sent as it is, without a history. A variant named by
`--variant` or by a PGN's `Variant` header is read by that variant's rules and sent with
`variant` set, which the core runs on Fairy-Stockfish; standard chess and Chess960 leave
`variant` unset and stay with Stockfish.

## Consequences
A change to how the command line reads a position must keep the history with moves and read a
variant by its own rules; the tests `analyze_reads_moves_and_keeps_their_history` and
`analyze_reads_a_variant_by_its_own_rules` hold both.

## Where
- `apps/cli/src/main.rs`: `analysis_request`, `variant_analysis_request`, `standard_analysis_request`, `three_lines`
- `apps/cli/src/play.rs`: `computer_game` (a `play` variant with rules other than standard
  chess's is played by Fairy-Stockfish, so Stockfish not being ready does not stop it; the core
  says so if Fairy-Stockfish is missing)
