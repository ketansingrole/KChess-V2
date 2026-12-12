# 0586. The position lookups' wire types carry Lichess's verdicts, each database's filters and meanings of absence

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The lookup contract types cross the wire between the core and every frontend, and `SavedLookup`
is also kept in the profile, so their field names cannot change. Their answers come from outside
KChess: Lichess's opening explorer, masters, player and tablebase databases, Lichess's cloud
evaluations, the Wikibooks "Chess Opening Theory" book, and a game database on this computer.
Several fields carry a meaning, a unit or a source's own naming that the name and type do not
show, and the frontends label, sort and do arithmetic on them. Fetching, checking and saving
these answers is 0202; the description and popularity are 0502; the offline tablebase answering
as Lichess's is 0311.

## Decision
The core fills the types with these meanings, and frontends rely on them.

Tablebase verdicts
- `TablebaseCategory` is a verdict for the side to move, by the name Lichess's tablebase gives
  it. A `cursed-win` is a win the fifty-move rule makes a draw, a `blessed-loss` the loss it saves;
  `maybe-` and `syzygy-` verdicts are uncertain about that rule. `for_opponent` maps each to the
  same verdict seen by the other side.
- `SavedLookup.category` is the position's outcome; `LookupMove.category` is the move's outcome
  for the side to move after it.
- `LookupMove.dtz` (and `SavedLookup.dtz`) is absent for a database move and null when the
  tablebase gives no distance (`present_or_null`).

Filters (`LookupOptionsFields`): each database uses the ones it understands, and the core drops
the rest (`normalize_options`).
- `speeds`: the Lichess and player databases.
- `ratings`: the Lichess database's rating groups, each the lower bound of its band.
- `player` and `color`: in the player database, whose games (a Lichess username) and with which
  colour; in a game database, a name its players' names match word by word, and the side they had.
- `modes`: the player database, rated, casual or both.
- `since`: games since this month (`YYYY-MM`); masters and game databases read it as a year.
- `until`: a game database's games up to this year (`YYYY`, or `YYYY-MM` read as its year).
- `database`: which game database (`gameDbStatus`'s ids), required for its lookups.
- `min_elo`: a game database's games whose players are both rated at least this.
- `variant`: the Lichess and player databases' variant; standard chess when absent.

Answers
- `LookupMove` holds the database's counts and the SAN checked against the position;
  `ExplorerGame.san` is the move played from the looked-up position, as SAN.
- `SavedLookup` is what `PositionLookup` answers without where it came from;
  `SavedLookup.total` counts the games in the database reaching the position (opening databases).
- `PositionLookup` is the saved lookup while it is fresh, or `stale` with a `message` when a
  refresh failed and the saved one is shown instead.
- `CloudEval` lines are from White's point of view, like the local engine's; Lichess's figures
  are whole numbers. `CloudLine.rank` is 1 for the best line, 2 for the next best; each line is
  at the evaluation's depth; `cp` is present when there is no forced mate; `mate` counts moves to
  mate, positive when White mates and negative when Black does; `pv` is UCI.
- `OpeningDescription` is a line's Wikibooks page as plain text, under CC BY-SA 4.0: it is shown
  with its `title`, a link to `url` and the licence. A `DescriptionBlock` is a paragraph, or a
  section heading when `heading` is set.
- `PopularityMonth` is one month (`YYYY-MM`) of a line's popularity: of the Lichess games at the
  position before the line's last move, the `share` (0 to 1) that went on with it, and how many
  `games` that was.

## Consequences
A change to any of these meanings is a wire change: the core, the frontends and the wire schema
change together, and `SavedLookup`'s shape also reaches what profiles already keep. A new filter
must say which databases read it and be added to `normalize_options`. The Wikibooks description
must keep its title, link and licence wherever it is shown. The generated wire schema no longer
carries these descriptions, so this record is where a frontend author reads them.

## Where
- `crates/kchess-contracts/src/types/lookups.rs`: `TablebaseCategory`,
  `TablebaseCategory::for_opponent`, `LookupOptionsFields`, `ExplorerGame`, `LookupMove`,
  `SavedLookup`, `PositionLookup`, `CloudEval`, `CloudLine`, `DescriptionBlock`,
  `OpeningDescription`, `PopularityMonth`
- `crates/kchess-core-lichess/src/lichess/lookups.rs`: `normalize_options`
