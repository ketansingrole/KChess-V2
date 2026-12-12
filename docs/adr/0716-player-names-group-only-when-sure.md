# 0716. A database's spellings of one player's name are grouped only when the first given names cannot belong to two players

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Sources write one player's name differently: "Carlsen, Magnus", "Carlsen,M." and "Magnus
Carlsen". A database offers to merge such spellings into one name (`gameDbMergeNames`), and a
merge renames every game that had the merged name, so grouping two players by mistake rewrites
their games under the wrong name. An initial alone ("M") can stand for any given name that starts
with it.

## Decision
`same_players` reads each name as a surname and given names, each folded as a search folds it
(`fold_name`): "Surname, Given" by its comma, else "Given Surname" by its last word, and a single
word is a surname alone (an account's name). Names group when their surnames match and their
first given names agree, an initial matching a whole name ("M" with "Magnus"). An initial that two
whole names with the same surname share ("M" with "Magnus" and "Mads") joins neither group: the
likely groups are offered and any it cannot be sure of are left out. Each group lists its most
played name first, and the groups with the most games come first.

## Consequences
A change that guesses an ambiguous initial, or matches on later given names, can offer a merge of
two players' games. The core lists at most `GROUPS` groups, so the order (most games first) decides
which ones a large database shows.

## Where
- `crates/kchess-domain/src/gamedb/names.rs`: `same_players`, `parse`
- `crates/kchess-core-gamedb/src/gamedb/names.rs`: `groups`, `GROUPS`
