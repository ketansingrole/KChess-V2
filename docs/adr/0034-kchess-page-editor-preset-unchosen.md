# 0034. Set the board shows no choice once a preset is set up

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Set the board offers the starting position, an empty board, popular openings and Practice's endgames. Once the board is edited, a choice left showing would name a board it no longer is.

## Decision
On `SelectEvent::Confirm` the preset is set up and the select's selection is cleared again (`set_selected_index(None)`).

## Consequences
The same preset can be chosen again to set the edited board back up. The select never says which preset the board came from.

## Where
- `crates/kchess-page-editor/src/lib.rs`: `EditorPage::new` (the preset select's subscription)
