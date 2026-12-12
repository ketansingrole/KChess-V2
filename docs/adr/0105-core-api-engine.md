# 0105. The engine's methods: one search per window, superseded and stopped by request, and reviews reported as they are stored

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The engine area's methods are a few calls over long work the core runs in the background, and
the core runs calls in any order, so a stop can arrive after a newer search started. Their
signatures do not say which engine answers, what an answer counts as, or how a stop chooses what
it stops.

## Decision
- `engineStatus` names the engine that plays `variant` (standard chess when absent): Stockfish,
  or for the variants Stockfish cannot play, the bundled Fairy-Stockfish.
- `installEngine` downloads and verifies the latest official Stockfish build into KChess's own
  folder; `updated` is false when the installed copy was already the latest and nothing was
  downloaded. `deleteEngine` deletes only that downloaded engine, never the bundled one or one
  the person chose. `trustEnginePath` trusts an executable chosen with the file picker.
- `bestLine` answers the best move at full strength with its score for the side to move, which
  practising with the computer rates each move by; it is in line, superseded and stopped
  (`stopEngine`) as `bestMove` is. `humanMove` runs one search of a few lines and plays one as
  often as people rated `rating` would choose it (`kchess_domain::games::human`); its options are
  `bestMove`'s, with their `movetime` in place of the rating's.
- `startAnalysis` replaces any running analysis and reports on `engine:analysis`.
  `stopAnalysis` with `kill` also closes the engine; with `client`, only that client's search
  stops, so a stop that arrives after a newer search started leaves the newer one running.
- `reviewGet` answers the stored review of these moves from this position; `variant` is given
  for a variant game only. `reviewRequest` reviews a game ahead of the automatic reviews (a
  Lichess game is looked up on Lichess first), answers what is stored so far, and reports the
  rest on `review:update`. `reviewSummaries` takes up to one history page of game ids.
- Lichess external engines: `registerLichessEngine` registers this computer's engine, served
  from here while serving is on (`engine:write`; reading needs `engine:read`). Renaming an engine
  another computer served makes it served from here afterwards, as the rename registers it again
  with this computer's provider secret. `serveLichessEngines` answers whether this computer
  serves now; while the person plays a live game it answers no request: the search in progress
  ends and serving waits for the game to end.
- Computer moves are searched per connection (each window plays its own computer game): a new
  search supersedes only the one the same connection asked for, waits in line behind other
  connections' searches, and `stop_connection` (a window's takeback or teardown) stops only that
  window's search; `stop_engine` supersedes them all. Scores are for the side to move, and a
  random move of the weakest levels (`go perft 1`) carries no score, as it is not the line the
  engine scored.
- `kchess-cli --engine <path>` trusts the path with `trustEnginePath` and saves it as the
  engine without a fingerprint prompt, as the app's own "your own Stockfish" setting does: an
  explicit operator path is trusted, and the core still checks the executable when it uses it.
- `Variant::standard_rules` names the variants Stockfish analyses: standard chess, and Chess960
  played in Stockfish's `UCI_Chess960` mode with king-takes-rook castling. Every other variant
  goes to Fairy-Stockfish under its `UCI_Variant` name, `Variant::fairy_name` (`3check`,
  `kingofthehill`, `racingkings` and so on), which is none for the two standard-rules variants.
  On the analysis board, only games under standard rules get Lichess cloud evaluation and the
  editor; every other variant is analysed and reviewed by Fairy-Stockfish
  (`AnalysisPage::fairy_variant`).

## Consequences
A change to which engine plays a variant, or to how a stop matches a search, changes these
answers for every frontend and must keep a late stop from ending a newer search.

## Where
- `crates/kchess-contracts/src/core_api.rs`: `EngineApi`
- `crates/kchess-core/src/facade/engine.rs`
- `crates/kchess-core/src/facade/lichess_engines.rs`
- `crates/kchess-core-engine/src/engine/provider.rs`
- `crates/kchess-domain/src/games/human.rs`
- `crates/kchess-core-engine/src/engine/search.rs`: `Search`, `Found`
- `apps/cli/src/main.rs`: `with_core`
- `crates/kchess-domain/src/variant.rs`: `Variant::standard_rules`, `Variant::fairy_name`
- `crates/kchess-core-engine/src/engine/status.rs`: `EngineLocations::variant` (the bundled
  Fairy-Stockfish, for the variants other than Chess960 that Stockfish cannot play)
- `crates/kchess-page-analysis/src/position.rs`: `AnalysisPage::standard_rules`,
  `AnalysisPage::fairy_variant`
