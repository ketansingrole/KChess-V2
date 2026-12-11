# 0149. A move tree written as PGN reads back as the same tree

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Studies are saved as PGN and reopened from it, and a copied line is PGN too. PGN reading puts a
comment written before a move (a variation's opening note) on that move only when the move opens
a variation; before the first child, which continues the line, the note is read back as the
previous move's, or as the game's own comment before the first move. A PGN variation that repeats
its main move (`1. e4 (1. e4 e5)`) made a second node of the same move, which no path could reach,
so editing its note changed the main line's. An edited Chess960 chapter, written with standard
rules' headers, reopened as standard chess.

## Decision
- When a move becomes the first of its siblings (promoting a variation, deleting the move before
  it, copying a line, or merging into the main line's move), its opening note leads its own
  comments (`continues_line`, and the `at == 0` case in `adopt`).
- A variation repeating a sibling's move is merged into that sibling: comments and NAGs join, and
  its moves are merged the same way, at every depth.
- A variant tree is written with its Variant header, and its FEN only when it starts elsewhere
  than its variant does. A standard-rules tree drops the Variant header except Chess960's, which
  names its shuffled start, and writes a FEN unless it is the usual start.

## Consequences
Every edit that changes which child is first must call `continues_line`. The tests
`a_promoted_variations_note_stays_on_its_move_when_saved`,
`a_merged_variations_note_stays_on_its_move_when_saved`, `a_copied_lines_note_stays_on_its_move`,
`a_copied_lines_first_note_stays_on_its_move`, `a_variation_repeating_its_main_move_joins_it`,
`a_variant_tree_is_written_in_its_variant` and `a_chess960_tree_keeps_its_variant` hold it.

## Where
- `crates/kchess-domain/src/tree.rs`: `adopt`, `continues_line`, `TreeNode::line_to`, `TreeNode::delete_at`, `TreeNode::promote`, `TreeNode::promote_one_level`, `tree_to_pgn`
- `crates/kchess-domain/src/tree/merge.rs`: `Merger::finish`
