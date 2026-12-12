# 0370. Merged games make a move tree, the most played move first, with only the notes that belong to a move

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The Database page's "Merge into a study" turns many games into one study chapter. The games can
reach one position by different move orders, they carry their own variations, comments and NAGs,
and their comments hold commands (`[%clk]`, `[%emt]`, `[%eval]`) that describe one game's moment
rather than the move. The games are read from a database, which can hold far more than a chapter
can, and once written the label naming a game sits inside a PGN comment, which ends at `}`.

## Decision
- The result is a move tree, not a position graph: a node is the moves that lead to it, so a
  transposition stays on a branch of its own, as it was played.
- Every game's moves join from their common start; the first game merged sets the start and the
  variant, and a game from another start or variant is left out. At each branch the move played
  most often on the games' main lines is the main line and the others are its variations, the most
  played first; a tie keeps the order the moves were met, so the first game's move wins. A game's
  own variations come along, counted as played by none of the games.
- Moves are kept in a flat list of slots, the root first, each move placed after the move before
  it and siblings in the order they were met (each game's children in the game's own order). The
  tree is built from the back of that list, so every move's continuations exist before it, and a
  stable sort by times played keeps a tie in the order met.
- Games are offered one at a time (`Merger`), so a caller reading a database stops once
  `MAX_GAMES` are in or a game would take the tree past what a chapter holds (`MAX_NODES`).
- The games' comments and NAGs on a move are kept, a comment two games share only once; the
  commands of one game's moment (`MOMENT_COMMANDS`) are taken out of a comment, and a comment left
  with nothing else is dropped. A comment without them is kept exactly as written.
- Each game's main line ends with a comment naming it: its players, the result when decided, its
  event and year, leaving out what its headers leave unknown, and without `{` or `}` so the
  comment stays one comment when written as PGN.
- A merge that would not fit a chapter is refused before anything is saved: the facade writes the
  merged tree as PGN and checks it with `kchess_domain::tree::valid_pgn`, which applies the limits
  the reader applies when a chapter is opened, so whatever is saved can be opened again.

## Consequences
A change to the merge must keep a slot after its parent's and siblings in the order met, or the
build in `Merger::finish` loses moves or breaks ties differently. Counting transpositions as one
position would change the tree's meaning and its paths. The test
`a_transposition_stays_on_its_own_branch` holds the move-tree decision, and
`the_merged_tree_written_as_pgn_reads_back_the_same` the ordering and round trip.

## Where
- `crates/kchess-domain/src/tree/merge.rs`: `Merger`, `Slot`, `Merger::finish`, `Merger::join`,
  `MOMENT_COMMANDS`, `without_moment`, `label`
- `crates/kchess-core/src/facade/gamedb.rs`: the merge into a study chapter (`valid_pgn` before saving)
