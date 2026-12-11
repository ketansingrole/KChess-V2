# 0121. A database position lookup sums the opening tree and the position index, and replays games when filtered

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The explorer looks a position up in a game database the way Lichess's explorer shows one: the moves played from it with their results, and its best-rated games, at any depth. The opening tree (`tree`) holds each game's first `index_depth` plies and answers an unfiltered lookup there in one indexed read, but it counts every game, so it cannot answer for a player, the side they had, years or a rating. Past those plies only the position index (`deep`) knows anything: which games passed through a position's structure, not which moves they played.

## Decision
A lookup is two parts, summed. For a game's first `index_depth` plies the tree answers when there is no filter; with filters, every game the filters keep is replayed up to `index_depth`. Past those plies, the games the position index lists for the position's structure are replayed, a handful of games; while a file's position index is not built yet (`passed` answers `Some(None)`), every game is replayed instead, slower and with the same answer.

A replay stops a game as soon as it can no longer reach the position: it has fewer pieces than the position, has moved a pawn the position still has on its home rank, has lost a castling right the position still has (`Reachable`), or could not capture its way down to the position's pieces before the plies that count end (`Target::in_time`, one capture a ply at best). A replay checks the side to move and the board before the position key, since most positions fail on those.

When the tree holds no move from the position, no game of the file reached it on the tree's plies, so none the filters keep did either: the filtered first part is skipped without replaying (`found`, `reached_at`). An unfinished game counts in no result: the tree leaves it out, and the replay's filters (`Filters::of`) leave it out too, so both parts count the same games.

Counts are summed alike in any order, and of games rated alike the first is the best (`Stats::add`); the parts gathered by many threads are joined in the order their games were read. Either way, the answer is the one replaying every game in turn would give. A game listed for a position that reached it both before and past the tree's plies is listed once.

The `deep` table holds, by bucket, the structures each finished game passes through past the
opening tree. A file's games from before that migration are indexed by `deep::ensure` once the
file opens to write, which sets `meta.deep_built`; until then a lookup past the tree replays every
game.

## Consequences
The filtered first part, and every lookup on a file without a position index, cost a replay proportional to the games kept; the next record says how that replay is read. A change to which games the tree counts must make the same change to `Filters::of`, or the two parts disagree. The early stops must stay sound: any test added to `Reachable` must be one no later position of a game can undo.

## Where
- `crates/kchess-core-gamedb/src/gamedb/explore.rs`: `found`, `reached_at`, `passed`, `Reachable`, `Target`, `follow`, `replay`, `Filters::of`
- `crates/kchess-core-gamedb/src/gamedb/tree.rs`: `Stats::add`
- `crates/kchess-core-gamedb/src/gamedb/deep.rs`: `games`, `built`
- `crates/kchess-core-gamedb/src/gamedb/deep.rs`: `ensure`
- `crates/kchess-core-gamedb/src/gamedb/schema.rs`: `MIGRATIONS`, `create`
