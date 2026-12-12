# 0705. The online page's side lists read Lichess's challenge colour from the challenger, show ratings without a fraction and keep the bots last

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Beside the find-a-game form, the online page lists the challenges to and from the connected
accounts, the games in progress and the bots online. Lichess gives a challenge's `color` as the
challenger's colour ("random" for random colours), whichever side of the challenge the account is
on. Ratings come as JSON numbers, which may be written with a fraction (`1800.0`) and would then
print as written. The bot list loads late and can be long.

## Decision
- `color_text` says the colour the player plays: the challenge's colour for a challenge the
  account sent (`ChallengeDirection::Out`), the other one for a challenge it received, and random
  colours as such.
- `rating` reads a rating as an `f64`, so it prints as "1800", not "1800.0".
- `OnlinePage::lists` puts the bot list last, so however many bots come, nothing under them moves
  as they load.

## Consequences
A challenge row that showed `color` as it came would tell the receiver the wrong colour. A card
added under the bot list would jump while the bots load.

## Where
- `crates/kchess-page-online/src/lists.rs`: `color_text`, `rating`, `OnlinePage::lists`
- `crates/kchess-page-online/src/bots.rs`: `OnlinePage::bot_list`
