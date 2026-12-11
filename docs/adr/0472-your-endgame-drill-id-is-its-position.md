# 0472. A drill made from an endgame of your games is identified by its position, not its game

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Practice → Endgames turns the endgames your games let slip (`calls::GameDbYourEndgames`) into
drills, and the core keeps each drill's runs (finished, and when it is due again) by the drill's
id. Your games is written again as games sync, and the rewrite numbers its games afresh. A drill
named after its game's id would then hand its runs to another game's endgame, or to none.

## Decision
`your_drill` names a drill `own:` followed by the position's FEN (`YourEndgame::fen`), never by
`YourEndgame::game`. The same position is the same drill whichever game it came from; another
position is another drill.

## Consequences
Two games that reach the same position before the same slip share one drill and its runs. A change
to the id loses every run recorded under the old one.

## Where
- `crates/kchess-page-practice/src/endgames.rs`: `your_drill`, `tests::your_endgames_drill_keeps_its_id_when_its_game_is_numbered_afresh`
