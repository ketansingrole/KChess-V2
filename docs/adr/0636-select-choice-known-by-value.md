# 0636. A select's entry is known by its value, not its label

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
One select can list entries from different sources under the same name: the board editor's
presets put popular opening positions beside endgame drills, and a study and an opening may
share a label.

## Decision
`Choice` carries a value beside its label, and as a searchable list item it is identified by
that value (`SearchableListItem::value`); the label is only what is shown.

## Consequences
Code that finds or remembers the chosen entry must compare values, never labels, and every
entry's value must be unique within its select.

## Where
- `crates/kchess-ui/src/widgets/cards.rs`: `Choice`
- `crates/kchess-page-editor/src/lib.rs`: `presets`
