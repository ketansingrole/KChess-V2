# 0354. Core messages carry ids the app words

Status: Accepted, 2026-12-10.

## Context
ADR 0352 put the app's own words in English, German and Arabic, but the core crates, the client
and the service composed their errors, notices and status lines in English and sent them as text:
every refusal a player meets, the online game's status lines, the activity feed. A frontend could
only show them as they came.

## Decision
- **A message is an id and its arguments.** `kchess_domain::said::Said { id, args }`, re-exported
  as `kchess_contracts::said`, names an entry of the core's catalog
  (`crates/kchess-domain/src/said/en-GB.ftl`, with `de.ftl` and `ar.ftl`). Arguments are numbers,
  text, or another `Said`, so a message can hold a message (a reason inside a sentence). The
  `said!` table in `said/words.rs` names each entry as a constant or a function whose parameters
  are its variables; a test fails when the table and the catalog disagree.
- **It lives in `kchess-domain`.** The online game's state machine writes status lines too, and
  `kchess-contracts` builds on the domain, so the type sits below both.
- **The English stays on the wire beside it.** `CoreError` keeps `message` (written from `said`
  in English) for the log, the command line and older clients, and gains `said`;
  `Answer::Failed`, `StartReport::Failed` and `Frame::Refuse` carry `said` beside their text.
  Events and answers whose words were the core's now carry a `Said` where they carried a String:
  the online connection and lobby, `online:error`, watching, analysis and review failures,
  downloads, tournaments and their problems, custom themes, the activity feed, insight bands and
  challenges' problems.
- **The app words it.** `kchess_ui::text::said` writes a `Said` through the catalog in the
  language shown; the core's entries are one more area of the app's catalog, so a page that
  renders a `Said` when it draws relabels with the rest (ADR 0353). `AppCore::request` rewrites a
  failure's `message` in the language shown, so code that shows `cause.message` reads German or
  Arabic without changing.
- **What is not KChess's own stays data.** `Said::data(text)` carries text verbatim: Lichess's own
  reasons and free text, file and folder names, a library's error, a player's own words.
  Plural and sentence order are the catalog's: a count is a number argument and a sentence that
  varies by case is one entry with a Fluent selector, never English joined in code.
- **The sign-in page** the core serves to the browser is written in the browser's
  `Accept-Language` (English, German or Arabic, with `dir="rtl"` for Arabic), since the core does
  not know the app's language.
- **Two boundary tests hold it** (`tooling/xtask/src/boundaries/messages.rs`): the core-side
  crates may not pass a literal or a `format!` to `Said::data`, and a contract field named like
  words (`message`, `error`, `problem`, `reason`, `text`…) may not be a String unless it is listed
  as data with the reason. `CoreError` has no constructor from a string at all.

## Consequences
- A new error or notice in the core is a catalog entry in en-GB, de and ar; the tests name the
  file when one is written as data or a new contract field carries words as a String.
- `kchess-domain`'s own sentences (the board editor's and PGN reader's problems, the computer
  game's verdicts, lessons) and names it writes for players ("Anonymous", "Stockfish level 3")
  are still English; they are domain text the next step moves to ids.
- The app still keeps some failures as the string it showed (an engine page's last error); those
  are written in the language shown when they arrive, not again after a switch.
