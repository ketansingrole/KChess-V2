# 0547. A Lichess page whose address has a link's shape is named and read as no link

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess serves list and lobby pages at addresses with the same shape as the links KChess reads.
`broadcast/by/someone` lists a user's broadcasts, where `broadcast/slug/ID` names a tournament.
The daily puzzle's page and the theme pages (`training/daily`, `training/short`) share the shape
of a puzzle's link, `training/ID`. The tournament lists `tournament/calendar` and
`tournament/featured` are eight letters, the length of an arena's id. `racer` alone is the puzzle
race lobby. Nothing in such an address marks it as a page rather than an id.

## Decision
Each reader refuses the pages Lichess serves at its shape by name: `broadcast_link` refuses a
path starting `by`, `training_link` refuses the keys `is_training_page` knows (the daily puzzle
and every theme), `tournament_link` refuses `TOURNAMENT_LIST_PAGES`, `game_link` refuses
`NOT_GAMES`, and `racer_link` needs a race id.

## Consequences
A page Lichess adds at one of these shapes is read as an id until its name is added to the
reader's list; KChess then asks Lichess for something that does not exist and says so. The tests
beside each reader hold the pages known today.

## Where
- `crates/kchess-domain/src/links.rs`: `broadcast_link`, `training_link`, `tournament_link`,
  `TOURNAMENT_LIST_PAGES`, `game_link`, `racer_link`
- `crates/kchess-domain/src/puzzle.rs`: `is_training_page`
