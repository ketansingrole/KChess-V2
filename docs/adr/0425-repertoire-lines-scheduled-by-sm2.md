# 0425. Repertoire lines are scheduled by SM-2, one card per named line, in a versioned document

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The repertoire trainer drills lines: the moves from a tree's root to one of its leaves, for a
repertoire (a study or an opening, and the side played; the same key the trainer counts misses
under, `studyId:color` or `opening:<name>:color`). Each line needs a schedule that survives across
releases and profiles, under a name that stays the same while the tree is edited around it. The
schedule is a library document in the profile, so its shape, its line names and its bounds are an
invariant every stored profile relies on.

## Decision
- **Schedule.** Each line drilled gets an SM-2 `Card`: an interval in days (0 after a lapse), an
  ease, a due time in milliseconds since the epoch, right answers in a row and lapses. A line
  finished without a mistake is answered right, anything else wrong. A wrong answer makes the line
  due at once and lowers its ease by 0.2, down to `MIN_EASE`. A right answer on a due or new line
  moves it out 1 day, then 6, then by its ease, at most `MAX_INTERVAL_DAYS`, and raises its ease
  by 0.1 up to `START_EASE`: a new line's ease is also the most it recovers to. A right answer on a
  line not yet due leaves its card unchanged, so drilling at will does not push lines out.
  `replay` folds a drill's answers through the same review, so puzzles and runs share it. A line
  counts as answered right only when it had neither a wrong move nor a shown move: showing the
  answer (`Repertoire::show_answer`) marks the line missed, as the move was not remembered.
- **Line names.** A line is named by its UCI moves from its root, separated by single spaces. When
  the tree does not start from the standard position, the name is prefixed with `root_tag` of the
  root FEN and a colon: FNV-1a (32-bit) as 8 lowercase hex digits. `valid_line` accepts only that
  form, at most `MAX_LINE_CHARS` long.
- **Document.** The schedule is stored as `{ "version": 1, "lines": { key: { line: card } } }`.
  Any other shape or version reads as no schedule, so every line of an older profile is new.
  Decoding keeps the first `MAX_KEYS` repertoires and `MAX_LINES` lines of each, in stored order,
  and drops a key, line or card that does not read.
- **Bounds.** `record` refuses a repertoire name that is empty or longer than `MAX_KEY_CHARS` UTF-16
  units, a line that is not a valid name, and a new repertoire past `MAX_KEYS`. A repertoire at
  `MAX_LINES` makes room for a new line by dropping the line due last.

## Consequences
Changing `root_tag`'s hash, the line name form or the document shape orphans every stored card of
the lines it renames; such a change needs a new `SCHEDULE_VERSION` and a migration. Eviction drops
the line a player would see last, so a full repertoire loses its best-learned line rather than the
one being answered. The test that checks eviction gives every line a different due time, since a
tie would make `max_by` pick the last line written.

## Where
- `crates/kchess-domain/src/training/repetition.rs`: `Card`, `Card::review`, `replay`, `valid_line`, `root_tag`, `line_id`, `decode_schedule`, `encode_schedule`, `record`, `START_EASE`, `MIN_EASE`, `MAX_INTERVAL_DAYS`, `MAX_KEYS`, `MAX_LINES`, `MAX_KEY_CHARS`, `MAX_LINE_CHARS`
- `crates/kchess-domain/src/training/repertoire_lines.rs`: `line_id`
- `crates/kchess-page-practice/src/repertoire/choices.rs`: `miss_key`
- `crates/kchess-page-practice/src/repertoire/drill.rs`: `Repertoire::show_answer`, `Repertoire::review_line`
