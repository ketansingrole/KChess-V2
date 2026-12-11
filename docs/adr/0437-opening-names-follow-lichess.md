# 0437. Opening names, the openings tree, Wikibooks titles and puzzle keys follow Lichess

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
KChess names openings from Lichess's CC0 table of named lines (`crates/kchess-domain/data/openings.json`),
each an ECO code, a name and UCI moves from the starting position. Several lines can reach the same
position, and several lines can share one name. Lichess gives a position the name of the shortest
line reaching it, the first in the table on a tie, and names a game by stepping back from its
position until it reaches a named one. Only games under standard rules have names. Lichess links
a line to the Wikibooks "Chess Opening Theory" page titled by its SAN moves
(`Chess_Opening_Theory/1._e4/1...e5/2._f4`), and names an opening's puzzles by its family and first
variation (the depth of puzzles' `OpeningTags`), without accents or punctuation, spaces as
underscores (`King's Gambit Accepted: Kieseritzky Gambit, Long Whip` →
`Kings_Gambit_Accepted_Kieseritzky_Gambit`).

## Decision
- `build_table` keys each position a line reaches by its repetition key (the first four FEN
  fields) and keeps the index of the first of the shortest lines reaching it.
- `opening_at` walks a game's moves forward once and keeps the last named position it passed,
  which is the answer stepping back from the end would find. It answers none for any variant but
  standard.
- `build_opening_tree` splits a name into its family (before `: `) and variations (split on `, `).
  Where several lines share a name, the shortest gives the entry its ECO code and moves. A family
  named after another family (`King's Gambit Accepted` after `King's Gambit`) goes under the
  longest such family, labelled with the rest of its name (`Accepted`). Families are moved in
  `longest_first` order, so each has gathered its own sub-families before it moves under its
  parent. Every level is sorted by label, ignoring case. An entry no line is named for exactly has
  no `eco` or `moves`.
- `wikibooks_title` writes Lichess's Wikibooks page title from a legal line's SAN moves.
- `opening_key` writes Lichess's puzzle opening key from a name.
- `POPULAR` lists, by the line that names each, the openings the Openings page lists first and
  the board editor's Set the board offers; `popular_positions` gives each one's name and position.

## Consequences
A change to the tie rule, to the stepping back, or to the key's accents and punctuation makes
KChess's names, tree or puzzle keys disagree with Lichess's. Lines in the table must stay in
Lichess's order, since ties go to the first.

## Where
- `crates/kchess-domain/src/training/openings.rs`: `build_table`, `opening_at`, `OpeningNode`, `build_opening_tree`, `wikibooks_title`, `opening_key`, `POPULAR`, `popular_positions`
- `crates/kchess-page-openings/src/catalog.rs`
- `crates/kchess-page-editor/src/lib.rs`
