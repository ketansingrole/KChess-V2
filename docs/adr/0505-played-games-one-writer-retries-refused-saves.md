# 0505. The played games are written in order by one writer, which keeps refused writes for the quit and tracks each session's base

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Every page lists the played games from one list, newest saved first as the core lists them, and a
save, a removal or an Undo must show at once. The app must be able to wait for the writes while it
quits, when the UI thread may no longer run. A write the core refuses (a full disk, a stale
session) leaves the list showing what the profile does not keep. A page's session, or its place in
history, names played games, so it must not land before them. Another window can save or remove a
game, and a read of the profile started before a local save or removal would bring a deleted game
back. A session save names the session it was based on (ADR 0165); a page reads its session off
the UI thread, and that read can fail (ADR 0466).

## Decision
- `PlayedGames` changes its list at once and sends each change (`Write`) through one `Writer` off
  the UI thread (`Saving`). Sessions (`save_session`) and session reads (`read_session`) go
  through the same queue, so a session is saved after the game writes sent before it.
- `Saving` keeps the newest refused write of each game and session (`Write::key`), with why, and
  sends them again when the quit flush asks to retry (`flushed`). A later write for the same game
  or session replaces a kept one.
- A failure, and the first success after one (`None`), go to the page over a channel: a failure
  sets `PlayedGames::error` and reloads what the profile keeps; the next success clears it.
- `reload` waits for `Writer::written` (never retrying refused writes, so a failure's own reload
  does not loop), then reads the profile's games, and shows them only if no game was saved or
  removed here since the read started (`Reads`, ADR 0119). A change to `ProfileArea::PlayedGames`
  from another window reloads the same way.
- `Saving::read` holds each session kind a page read, as the profile holds it as far as this app
  knows: as read, then as last saved. A `Write::Session` is sent with that as `based_on`. A save
  that failed leaves it, so the next is made over what the profile still has; one refused as stale
  stays refused until the page reads again. A failed read (`read_session` with `None`) drops the
  base, so the player's own new game is saved over whatever the profile has.

## Consequences
A new played-games write must go through `Write`, in queue order. A quit waits for every write
sent so far and reports a game still unsaved. A reload must never retry writes, and must never
show a read started before a local change. A session base must change only on a successful save
or a new read, or a save could replace a session continued elsewhere.

## Where
- `crates/kchess-ui-app/src/played.rs`: `Write`, `Write::key`, `Saving`, `Saving::send`, `init`,
  `PlayedGames::save_session`, `PlayedGames::read_session`, `PlayedGames::flushed`,
  `PlayedGames::reload`
- `crates/kchess-ui-app/src/writer.rs`: `Store`, `Writer`
