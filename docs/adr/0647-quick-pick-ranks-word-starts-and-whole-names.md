# 0647. Quick Pick ranks word starts, whole names and labels first, and highlights the text's own characters

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Quick Pick and the lists that search by text find entries by what a player types, and show why
each entry is there by highlighting the matched characters. A plain substring search would rank
"Appearance: Dark" beside "Appearance" for the query "Appearance", miss "otb" for Over The
Board, and rank a match in the middle of a word with one at its start. The highlight is a set of
character ranges into the label as written; a character that lowers to several characters (İ)
would shift every range after it if the search compared the lowered text.

## Decision
`match_query` needs every typed token to match the label or the entry's extra text (keywords,
details); only label matches are highlighted, and an extra-text match counts half. A token
scores highest as a whole substring at a word start (more at the label's start), then as a
substring in the middle of a word, then as a subsequence that starts at a word start
("otb" → Over The Board), favouring word starts and runs of adjacent characters. A query naming
the whole label adds `EXACT_LABEL_BONUS`, so "Appearance" comes before "Appearance: Dark".
Ranges are inclusive character indices into the label; `match_token` skips a label whose
lowered form has a different number of characters, and `lower` leaves a character that lowers
to several as it is, so `found` keeps its ranges to the text's own characters. `byte_ranges`
turns them into the byte ranges a `StyledText` highlights.

## Consequences
A change to the scores must keep this order: whole name, word-start substring, mid-word
substring, word-start subsequence, extra text. A search that folds text another way must still
fold one character to one character, or its ranges no longer point at what was matched.

## Where
- `crates/kchess-ui/src/quick_pick.rs`: `match_query`, `match_token`, `word_start_subsequence`,
  `EXACT_LABEL_BONUS`, `lower`, `found`, `byte_ranges`
- `apps/gpui/src/palette/command.rs`
