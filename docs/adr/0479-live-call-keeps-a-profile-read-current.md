# 0479. A live call keeps one profile read current, and a change made here wins over reads started before it

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A page used to read the profile once, listen for `profile:changed`, read again, number its reads
so a late answer could not overwrite a newer one, and read again when its own change raced a
read. Each page did this by hand. `profile_changes` ignores a change that came from this app's own
connection, so a change made here is only seen if the page shows it itself. Two writes answered
the other way round once left the first write's answer shown, without the second's change.

## Decision
`Live` does all of it for one typed call whose declaration names the profile areas it reads
(`#[reads(..)]` in `core_api!`, `CoreCall::READS`); `Live::new` refuses at compile time a call
that names none.

- It reads when made, again whenever one of those areas changes (another window, the command
  line, the core's own work) and after reconnecting to the core.
- Only the latest read's answer is shown (`Reads`, ADR 0119). The latest read's wait is held in
  `Live::work`: replacing it drops the earlier read, which `AppCore::lookup` stops in the core.
- `Live::edit` shows a change made here at once; a read already under way no longer counts, as it
  may have been answered before the change, and is read again.
- `Live::send` shows its change through `edit`, then reads the profile's own answer whether the
  write worked or not, so a refused write puts back what the profile keeps; its failure is logged
  under the live call's area.
- `Live::write` sends a write whose answer is the call's own answer as the write left the
  profile, and adopts it only if no change was made here since (`edit`, `send`, `adopt` or a
  later `write`): the later change's answer is newer. Its failure goes to the caller; the answer
  shown stays.
- A failed read is logged under its area and shown (`Live::error`) until a read succeeds.
- The answer is replaced only when it differs, so observers redraw only for a real change.

## Consequences
A page that shows profile data through `Live` must make its own changes through `edit`, `send`,
`adopt` or `write`, never a plain request, or a read in flight can show the old value over it and
no `profile:changed` from this connection will correct it. A call made live must declare what it
reads.

A live read is read again whenever its areas change, so the core method behind it may change
nothing itself: a method that wrote as it read would write again on every change it caused. A
method declared with `#[reads(..)]` declares no writes, and its typed call names the same areas as
its row in `METHODS`.

## Where
- `crates/kchess-ui-app/src/live.rs`: `Live`, `Live::new`, `Live::refresh`, `Live::settle`, `Live::edit`, `Live::adopt`, `Live::write`, `Live::send`
- `crates/kchess-ui-app/src/core.rs`: `profile_changes`, `Reads`
- `crates/kchess-page-watch/src/broadcasts.rs`: `Broadcasts::alerts` (the round alerts the player
  set; an alert set here makes reads asked before it out of date: such a read, answered after the
  bell was pressed, once turned the alert back off)
- `crates/kchess-contracts/tests/core_api.rs`: test
  `a_live_read_writes_nothing_and_its_call_names_its_areas`
