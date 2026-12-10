# 0235. Players shows only answers to its latest lookup, read as the online account

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Opening a player starts a profile read and, once it answers, the reads that follow from it
(record in a speed, presence, recent games, rating history, tournaments, activity). Your record
against the player and how the online account stands with them on Lichess (following, blocking)
depend on which account asks. The online account can change while a player is open, and the
person can look up another name, or type one that is not a Lichess username, while a lookup is
still on its way. A search that is refused while an earlier one is on its way would otherwise let
that earlier answer show its profile under the error and put its name back in the box over what
was typed. A block or unblock can answer after the account or the player has changed.

## Decision
- `PlayersPage::profile_loading` numbers each lookup: the profile and every request that follows
  from it count only while that lookup is the latest, and `PlayersPage::lookup` refuses an
  invalid name through it, so the refusal also stops the lookup on its way.
- `PlayersPage::extras_account` names the account the record and relation were read as;
  `PlayersPage::account_changed` reads them again when the online account is another one.
- `PlayersPage::account_epoch` numbers each read of the record and relation; an older read's
  answer, and a block's answer after another account or player (`PlayersPage::toggle_block`), are
  dropped, and the relation is read anew instead.

## Consequences
A new read about the open player must check its turn on `profile_loading`, or on `account_epoch`
when it depends on the online account. A late answer is lost, never merged.

## Where
- `crates/kchess-page-players/src/lib.rs`: `PlayersPage::profile_loading`, `PlayersPage::lookup`
- `crates/kchess-page-players/src/lib.rs`: `PlayersPage::extras_account`, `PlayersPage::account_epoch`
- `crates/kchess-page-players/src/lib.rs`: `PlayersPage::account_changed`, `PlayersPage::load_account_extras`
- `crates/kchess-page-players/src/lib.rs`: `PlayersPage::toggle_block`
