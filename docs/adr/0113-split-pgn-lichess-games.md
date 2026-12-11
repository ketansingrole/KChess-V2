# 0113. A multi-game PGN is split where a blank line comes before a tag, outside comments and strings

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Lichess separates the games of a study's PGN with blank lines before a tag. A blank line or a `[`
inside a comment (`{…}`, `;…`) or a tag's quoted string is the game's own text and must not split
it.

## Decision
`split_pgn` scans the text once, tracking the closing character of the comment or string it is in
(an escaped character inside a string is the string's own). Outside them it splits as
`\n\s*\n(?=\[)` would: at a newline followed by whitespace, a second newline and a `[`. The newline
that ends a `;` comment may still start that blank line. Each part is trimmed and kept only when
it starts with a tag.

The Lichess client splits a downloaded study with the store's own `split_pgn`, `chapter_name`,
`study_name` and `tag_value`, so a download and an upload read the chapters as the store keeps
them.

## Consequences
A change to the splitter must keep comments and strings whole and the `;` comment's newline
counting toward the blank line.

## Where
- `crates/kchess-core-store/src/store/studies.rs`: `split_pgn`
- `crates/kchess-core-lichess/src/lichess/studies.rs`: `lichess_study_chapters`, `group_studies`, `baseline_chapter`
