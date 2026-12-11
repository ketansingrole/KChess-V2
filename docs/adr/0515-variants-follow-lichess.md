# 0515. Variants are Lichess's: its keys, its picker order and its draw rules

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
KChess plays the variants Lichess plays and reads Lichess games, so a variant is named on the
wire by its Lichess key. Lichess also sends `fromPosition` (or no variant at all) for a game of
standard rules from another start, which is not a variant of its own. Lichess draws a game by
repetition and the fifty-move rule only in some variants: standard chess, Chess960, King of the
Hill, Three-check and Atomic, not Antichess, Horde, Racing Kings or Crazyhouse.

## Decision
- `Variant` is serialized as its Lichess key. `Variant::ALL` lists the variants standard first,
  in the order the variant pickers show them, and `VARIANTS` lists their keys: the one list
  every crate checks a variant against.
- `Variant::from_lichess` and `Named<Variant>::played` read `fromPosition`, the empty key and a
  missing key as standard chess, and a key KChess does not play as none; a `Named<Variant>`
  keeps an unknown key as Lichess sent it and labels it by itself.
- `Variant::counts_repetition` holds Lichess's list of the variants where repetition and the
  fifty-move rule draw, and `setup_draw_reason` asks it.

## Consequences
Adding a variant means adding it to `ALL` where the pickers should list it, with its Lichess
key, and deciding from Lichess's rules whether it counts repetition. Reordering `ALL` reorders
every picker.

## Where
- `crates/kchess-domain/src/variant.rs`: `Variant`, `Variant::from_lichess`,
  `Variant::counts_repetition`, `Named<Variant>::played`
- `crates/kchess-domain/src/records/games.rs`: `setup_draw_reason`
