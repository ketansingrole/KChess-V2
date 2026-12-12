# 0236. Players works around what Lichess and Chess.com do not give

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
- Lichess keeps no notes and allows no messages for an account in kid mode.
- Lichess lists a player's private notes newest first.
- Lichess sometimes answers "not found" for every player's recent games.
- Lichess sometimes sends no rating history for a player who has rated games.
- Lichess finds the game a player is playing, given only the player.
- Chess.com has no player search to ask.

## Decision
- In kid mode Players reads no notes (`PlayersPage::load_account_extras`) and offers no Message
  action (`PlayersPage::actions`, `PlayersPage::open_message`). The notes card is not built in kid
  mode, nor for the account looking at itself (`PlayersPage::notes_card`).
- A note added is inserted at the front of the shown notes (`PlayersPage::note_added`), so the
  list keeps reading as Lichess lists it.
- A failed read of recent games is shown beside the profile (`games_error`), never as a failed
  lookup.
- When Lichess sends no rating history, `PlayersPage::load_activity` rebuilds one from the
  player's recent rated games; when the profile has rated games but there is still nothing to
  chart, `PlayersPage::withheld` says Lichess withheld it and offers to read it again.
- Watch follows `Link::WatchPlayer` with the player's name, not a game id.
- For a Chess.com player, `PlayersPage::search_names` offers only the names known here
  (`player_search::remember`).

## Consequences
A failure of one of these reads must stay beside the profile, not replace it. If Lichess or
Chess.com change these behaviours, the workarounds can go.

## Where
- `crates/kchess-page-players/src/lib.rs`: `PlayersPage::load_account_extras`, `PlayersPage::actions`, `PlayersPage::open_message`
- `crates/kchess-page-players/src/lib.rs`: `PlayersPage::load_activity`, `PlayersPage::withheld`
- `crates/kchess-page-players/src/lib.rs`: `PlayersPage::act`, `PlayersPage::search_names`
- `crates/kchess-ui-nav/src/link.rs`: `Link::WatchPlayer`
- `crates/kchess-ui-data/src/player_search.rs`: `remember`
- `crates/kchess-ui-app/src/accounts/details.rs`: `Accounts::kid_mode` (the online account in kid
  mode on Lichess: KChess then hides chat, messages and notes, as Lichess does)
- `crates/kchess-page-players/src/notes.rs`: `PlayersPage::note_added`, `PlayersPage::notes_card`
