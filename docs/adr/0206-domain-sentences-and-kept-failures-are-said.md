# 0206. kchess-domain's sentences and the pages' kept failures are `Said`

Status: Accepted, 2026-12-10.

## Context
ADR 0205 gave the core's messages ids, but `kchess-domain` still wrote about 150 English sentences
a player reads (the board editor's FEN problems, game-end reasons, the computer game's verdicts,
the online game's notifications, the coach's reasons and clues, practice ratings, lesson groups,
endgame drills' statuses, fallback names such as "Opponent" or "Stockfish level 3"), and pages
kept a failure as the string they first showed, so a language switch left it in the old language.

## Decision
- **The domain returns a `Said`, not a sentence.** Each of those sentences is an entry of the
  core's catalog (`crates/kchess-domain/src/said/`, en-GB, de and ar) and the function that wrote
  it returns the `Said`; a page writes it through `kchess_ui::text::said` when it draws.
- **What the domain writes on purpose stays text.** PGN tags and names ("Computer game
  (KChess)", "Players rated 2000", a variant's PGN name), the coach's prompts to a language
  model, log lines, and the keys of lesson and endgame groups (each group's title is a `Said`
  looked up by key). `DOMAIN_DATA` in `tooling/xtask/src/boundaries/messages.rs` lists them.
- **A boundary test refuses a new sentence.** It reads every string literal of `kchess-domain`'s
  shipped code outside `said/` and fails on one that reads as a sentence (a capitalised word
  followed by more words) unless `DOMAIN_DATA` lists it; another fails when an entry no longer
  matches anything.
- **Game-end reasons are stored in English and read back as ids.** `GameEnd.reason` is a `Said`
  that serialises as its English text, which is what earlier releases stored and read;
  `records::games::recorded` maps each known reason back to its id, and anything else reads as
  data. Saved games and sessions read and write as before.
- **A page keeps the `Said`.** Fields that hold a failure until the next attempt (`Loading`,
  `Live`, the engine panels' last error, the analysis board's study, cloud and review errors,
  Settings' notes, Watch's, Tournaments', Studies' and Puzzles' errors) hold a `Said` and write
  it when drawn. A failure shown once as a notice is written when it is shown.
- **The app's messages can be stored too.** The `messages!` macro gives each area a `said`
  module (`text::watch::said::is_not_playing_now(name)`) whose functions return the `Said` of an
  app message with arguments; a constant converts with `.into()`.

## Consequences
- A sentence a player reads cannot be added to `kchess-domain` as a literal; the test names the
  file and line.
- The heuristic reads literals: a sentence of one word, or one built only from `format!`
  arguments, passes it.
- The contracts' argument checks (`kchess-contracts/src/check`) still refuse in English; their
  refusals reach a page as data.
