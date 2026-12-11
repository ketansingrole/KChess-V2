# 0126. An earlier release's data is imported once into an empty profile, read as that release read it

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Earlier releases left either a JSON backup (`kchess-data.json`, with encrypted tokens in
`lichess-tokens.json`) or a main SQLite database. Both were written by JavaScript code, so their
values have any shape: a time is read as `Number(createdAt)` (absent is NaN, null is 0), a flag by
its truthiness, a missing setting as an empty string. Some values break KChess if taken as they are:

- Sorting games by a NaN time is not a total order, and Rust's sort may panic on one, poisoning the
  database lock.
- `accounts.username` is a nullable primary key: one NULL row breaks every load of accounts.
- SQLite keeps a mistyped value as written, and one such game row once failed every game page.
- `f64::min` drops a NaN, where JavaScript's `Math.min` keeps it.
- An older schema of the earlier database lacks some tables or columns, and a missing table fails a
  read with the same `SQLITE_ERROR` as any other mistake, told apart only by its text.

## Decision
A profile with nothing in it imports the JSON backup if there is one, archiving both files with a
`.bak` suffix, and otherwise the earlier database, opened read only. Values are converted with the
JavaScript rules in `kchess_domain::js`. Games are sorted newest first with a missing or invalid time
treated as the oldest, and at most `MAX_GAMES` are kept; a `games` or `accounts` value that is not a
list fails the whole import. Accounts without a non-blank name are skipped. A game is written only if
it reads back as a `LichessGame` with whole-number times and ratings (`Importable`); a game in
progress is kept as pending for its account. The sound volume keeps NaN when it caps at 1. Before
reading a table of the earlier database, its columns are checked through `pragma_table_info`; a table
or column an older schema lacks is read as empty. Older board settings (a preset instead of a board
theme) are converted by `backup_settings`.

## Consequences
A change to the import must keep the JavaScript conversions, the NaN-safe sort, and the shape check
before writing a game, or a single bad row can again break loads or panic under the database lock.
A profile with anything in it is not imported into, except for the deferred import of an earlier
database that could not be read (see the record on deferral).

## Where
- `crates/kchess-core-store/src/store/import.rs`: `migrate`, `imported_json_backup`, `newest_games`, `insert_backup_accounts`, `insert_backup_tokens`, `importable`, `Importable`, `Whole`, `has_columns`, `legacy_settings`, `legacy_game`, `backup_settings`, `number_json`
- `crates/kchess-core/tests/core/store_import.rs`:
  `null_accounts_and_null_tokens_are_skipped_without_encryption`,
  `a_backup_with_invalid_times_and_nameless_accounts_still_imports_and_loads`,
  `an_older_schema_imports_what_it_has_once`,
  `a_backup_whose_games_or_accounts_are_not_a_list_is_refused_in_plain_words`,
  `a_backups_chess_com_preset_becomes_the_green_board_only_without_a_theme`
