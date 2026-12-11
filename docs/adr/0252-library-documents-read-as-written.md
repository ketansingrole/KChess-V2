# 0252. Library documents are read as the earlier release wrote them, and written back in the form they were read

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The library's studies, played games and mistake drills are stored in the profile and sent by
frontends as JSON, and the stored ones were first written by JavaScript code. A Rust reader that
took only the shape it writes would refuse or change documents that earlier releases kept:

- The studies document's `version` was read with JavaScript's `Number(…)`, so `"2"` is version 2.
- A drill's judgment was written with JavaScript's `String(…)`: a drill stored without one holds
  the text `undefined`, and a judgment this release does not know is still a drill's judgment.
- Numbers come back from the profile fractional (`7.0`) where a command wrote them whole (`7`).
- A study stored before chapters existed has no `chapters` (absent or null), and a cloud link made
  before `downloadedAt` and `lichessModified` were kept has neither.
- One broken study, drill or cloud link would otherwise fail the whole library.

## Decision
Each document is read through a private `Stored*` record that reads each key once, with the types
the earlier reader required; the public type it decodes into is what the library keeps.

- **Studies.** `decode_studies` accepts version 1 or 2 by `js::to_number` and leaves out a study
  that does not decode, keeping at most `MAX_STUDIES`. A study without chapters is its one chapter
  (its own id, name and PGN); `chapters` that is anything but a list of chapters, empty, or longer
  than `MAX_CHAPTERS` is no study. A cloud link whose id is not eight ASCII letters or digits is
  dropped and the study kept. A study's `pgn` is its first chapter's.
- **Played games.** `decode_archived_game` needs every field but `clockSummary`, with its type;
  `clockSummary` may be absent but is a string when present (null is not). Every move must replay
  from the setup in its variant, and a variant KChess does not know refuses the game rather than
  reading it as standard chess. `finished` means the game will not be played on: a resumed game's
  entry stays open until then, and a game finished without a result is `unfinished`.
- **Drills.** `decode_mistakes` accepts version 1 and leaves out a drill that does not decode,
  keeping at most `MAX_MISTAKES`. An absent or null `variant` is standard chess; any other value
  must name a variant, and the solution must replay by its rules. A tactic this release does not
  know is no tactic, not a broken drill. The judgment is kept as `js::to_string` gives it
  (`Named<Judgment>`), so it writes back as the same text.
- **Number forms.** `Study::updated_at` and a drill's `due_at`, `streak` and `attempts` are
  `serde_json::Number`, read through `float` (as `serde_json` writes an `f64`, with a fraction), so
  a document read back from the profile writes as it was read, and one a command wrote stays
  whole. The `*_ms`, `streak` and `attempts` methods read them as `f64`.
- **Oracle.** The test module `by_value` keeps the readers the records replaced, picking each
  field from the `Value` with the JavaScript checks (`typeof v === 'string' && v.length <= max`,
  `Number.isFinite`); `played_games_read_as_before` checks that the record reads every variation
  of a stored game as they did.

Repertoire schedule: `decode_schedule` reads through the private records `StoredSchedule` and
`StoredCard`, each number through `Loose<f64>`: a number is read when it is one, and JSON's
numbers are always finite, so the record needs no finiteness check where the earlier reader had
one. `reps` and `lapses` must be whole and not negative. Every repertoire's misses
(`RepertoireMisses`) keep each count as a `serde_json::Number`, in the form it was written. The
test module `by_value` keeps the earlier reader, and `schedules_read_as_before` checks the
records read every variation of a stored schedule as it did.

## Consequences
A change to these readers must keep reading every document the earlier readers read, and keep
writing back a read document unchanged; the oracle test fails otherwise. Turning a number field
into a plain `f64` changes how documents are written back.

## Where
- `crates/kchess-domain/src/library.rs`: `decode_studies`, `decode_study`, `decode_archived_game`, `decode_mistakes`, `Study`, `StudyCloud`, `PlayedGame`, `Drill`, `float`
- `crates/kchess-domain/src/training/repetition.rs`: `decode_schedule`, `StoredSchedule`, `StoredCard`, `RepertoireMisses`
