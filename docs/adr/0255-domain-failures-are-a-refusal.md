# 0255. A rule of the domain that refuses answers a `Refusal`, and what cannot fail returns no `Result`

Status: Accepted, 2026-12-11.

## Context
Functions of `kchess-domain` answered `Result<_, String>`: the error was the sentence a player
reads. A caller could only show it or compare its text, the same sentence was written in more
than one place (`ILLEGAL_SETUP`, `SESSION_REFUSED`, `INVALID` in two training modules), and four
functions returned a `Result` they never failed with (`tree_to_pgn`, `ComputerGame::search_start`
and `archive_snapshot`, `Practice::next`), so their callers logged errors that never happened.

## Decision
- A domain rule that refuses answers `kchess_domain::refusal::Refusal`, an enum with one
  variant per reason. Its `Display` and `message` are the words a player read before, unchanged.
- `From<Refusal> for String` keeps `CoreError::new` and code that still carries text working,
  so the wire and the core's answers are word for word what they were.
- A function that cannot fail returns its value, not a `Result`.

## Consequences
A caller matches on the reason, not its wording, and a test compares a variant. A new refusal
is a new variant with its message. The text a player reads changes only in `Refusal::message`.

## Where
- `crates/kchess-domain/src/refusal.rs`
