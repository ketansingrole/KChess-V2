# 0599. Broadcast organising and standings types carry Lichess's units, formats and meanings of absence

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The broadcast contract types (`crates/kchess-contracts/src/types/broadcasts.rs`) cross the wire
between the core and every frontend, and most of them carry what Lichess sends or accepts for a
broadcast's players, standings and organising. Their names and types do not show the units, the
formats or what an absent field means:

- Lichess finds a player in a tournament by their FIDE id, or by their name when they have none.
- A player's points in a game are Lichess's text `1`, `1/2` or `0`, and absent while the game goes
  on.
- Lichess keeps each line of a tournament's info as the organiser gave it, leaves an info with
  nothing said out of its answers, takes FIDE's rating category (`standard`, `rapid`, `blitz`) for
  the time control, and up to four of the tournament's best players.
- A tournament's long description is Markdown.
- An edit of a round changes only the fields it names, unlike an edit of the tournament, which
  empties what it leaves out ([0414](0414-own-broadcasts-organised-from-what-lichess-answered.md)).

## Decision
The core fills, and sends, the types with these meanings, and frontends rely on them.

- `BroadcastPage` lists a creator's broadcasts newest first.
- `MyBroadcastRound.writeable` says the account may push games to, edit and reset the round;
  without it the account was only invited.
- `BroadcastPlayer.id` is the FIDE id, or else the name; `BroadcastPlayer.federation` is the
  federation's three letters.
- `BroadcastPlayerGame.game_id` is the board's id within its round; `BroadcastPlayerGame.points`
  is `1`, `1/2` or `0`, none while the game goes on.
- `BroadcastTeam.matches` counts the matches the team has played.
- `BroadcastInfo` holds each line as Lichess keeps it: `time_control` in words ("Classical"),
  `fide_time_control` one of `standard`, `rapid` or `blitz`, `players` up to four names.
  `BroadcastInfo::is_empty` leaves an info with nothing said out of an answer, as Lichess does.
- `BroadcastFormFields.description` is Markdown.
- `BroadcastSource.value` is empty for pushed games, and otherwise the address, game ids or
  players the kind reads.
- `BroadcastRoundFormFields` names only what changes: `source` none means pushed games for a new
  round and the source unchanged for an edit; `starts_at` is milliseconds since 1970; `delay` is
  how long moves wait before they show, in seconds.
- `BroadcastPushed` says how many pushed games Lichess took and why it refused any.
- The argument checks hold a broadcast's arguments to Lichess's own limits, so a refusal is said by
  KChess rather than by Lichess: a round's `starts_at` may not be before Lichess's earliest start
  (2013-01-01, `LICHESS_EARLIEST_START_MS`, 1_356_998_400_070 ms), and a round reads at most 100
  game ids or players (`MAX_SYNCED`).

## Consequences
A change to the core that fills or sends these fields, or to a frontend that reads them, must keep
these units and meanings, or change both sides and this record together. Renaming a field breaks
the wire.

## Where
- `crates/kchess-contracts/src/types/broadcasts.rs`: `BroadcastPage`, `MyBroadcastRound`, `BroadcastPlayer`, `BroadcastPlayerGame`, `BroadcastTeam`, `BroadcastInfo`, `BroadcastInfo::is_empty`, `BroadcastFormFields`, `BroadcastSource`, `BroadcastRoundFormFields`, `BroadcastPushed`
- `crates/kchess-core-lichess/src/lichess/watch/organise.rs`: `round_fields`, `tour_fields`
- `crates/kchess-core-lichess/src/lichess/watch/listings.rs`
- `crates/kchess-contracts/src/check/broadcasts.rs`: `LICHESS_EARLIEST_START_MS`, `MAX_SYNCED`
