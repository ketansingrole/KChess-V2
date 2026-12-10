# 0262. The explorer looks up a variant position only in a database that holds that variant, and falls back to Lichess's

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The explorer's databases do not all hold the same games. Lichess's opening explorer and a
player's Lichess games hold every variant. The tablebase holds Atomic and Antichess endings as
well as standard ones. The Masters database and a game database on this computer hold standard
chess only. Chess960 is standard chess from another starting position, so the Masters database
and the tablebase still answer for a Chess960 position.

## Decision
- `holds_variant` says which databases hold a variant's positions, and `variants_only` says
  whether a position's variant needs such a database (any variant except Chess960).
- `answers` combines the two. When the chosen database cannot answer for the position shown,
  `PositionExplorer::shown_prefs` looks the position up in Lichess's database instead, without
  changing the saved choice.
- `looked_up_variant` names the variant in the lookup only when the database holds it, so a
  Chess960 position is looked up as standard chess in Masters and the tablebase.

## Consequences
A database added to `PositionLookupKind`, or a database that starts to hold another variant,
must be added to `holds_variant`. The player's chosen database comes back once they return to a
position the database can answer for.

## Where
- `crates/kchess-ui-explorer/src/lib.rs`: `holds_variant`, `variants_only`, `answers`, `looked_up_variant`, `PositionExplorer::shown_prefs`, `PositionExplorer::options`
