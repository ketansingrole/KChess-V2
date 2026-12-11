# 0537. The validators' patterns are hand-written matchers, with generated Unicode tables

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The core's validators check text against patterns written as regular expressions: anchored,
with `\d` and `\w` meaning ASCII, and a new arena's name as JavaScript's
`^[\p{L}\p{N} ,.'&()-]*$` with the `u` flag (the general categories `\p{L}` and `\p{N}`).
Shipping a regex engine in the rules crate only to run these patterns would carry a regex parser
and its Unicode data into every frontend.

## Decision
Each pattern is a hand-written matcher in `patterns`. The ASCII ones go through `ascii_run`,
which compares the string's byte length with the pattern's bounds; this is right only because
every class it is given is ASCII, so bytes and characters agree. `arena_name` looks characters up
in two small tables of sorted, disjoint `char` ranges, `LETTERS` and `NUMBERS`, generated into
`unicode_tables.rs` from the Unicode data `regex-syntax` ships. `regex` and `regex-syntax` are
dev-dependencies only.

## Consequences
A matcher given a non-ASCII class must count characters, not bytes. The test
`unicode_tables_match_regex_syntax` rebuilds the tables and fails when the checked-in file
differs; after a Unicode update, rewrite it with `KCHESS_WRITE_UNICODE=1 cargo test -p
kchess-domain`. The test compares with CRLF turned into LF, because a Windows checkout with
`core.autocrlf` has the file in CRLF.

## Where
- `crates/kchess-domain/src/misc/patterns.rs`: `ascii_run`
- `crates/kchess-domain/src/misc/patterns.rs`: `arena_name`
- `crates/kchess-domain/src/misc/patterns.rs`: `tests::unicode_tables_match_regex_syntax`
- `crates/kchess-domain/src/misc/unicode_tables.rs`: `LETTERS`, `NUMBERS`
- `crates/kchess-domain/Cargo.toml`: `[dev-dependencies]`
