# 0414. Your own broadcasts are organised only from what Lichess last answered for that account

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Running a broadcast of your own (Watch, Broadcasts, Mine) meets three things the requests do not
show:

- Mine reads the account's broadcasts and, separately, the rounds it may edit. The rounds can
  answer after a newer read has begun. Asked for one account, then another, the first account's
  rounds once arrived last and were listed, and editable, as the second's.
- Lichess empties whatever an edit of a broadcast tournament leaves out: a change is the whole
  event, not the fields that changed.
- Lichess does not say who can see a broadcast: `BroadcastTourDetail` carries no visibility.

## Decision
- `adopt_my_rounds` takes the rounds only while the read they came with is still the latest one
  (`Loading::is_current` for the turn current when it was asked).
- `EventDialog` keeps the tournament being changed (`editing`), and `EventDialog::form` sends
  back what the form does not show (`BroadcastInfo` fields beyond format, location, time control
  and website) as it was.
- `EventDialog::new` chooses "Everyone" only for a new broadcast; an edit leaves who can see it
  unchosen, so the form cannot be saved until the organiser says again, rather than make a
  private broadcast public.

## Consequences
A change to Mine's reads must keep the turn check on every answer that follows from the first,
or a late answer lists another account's rounds. A new field of the event that the form does not
show must be carried over from `editing`. Editing an event costs one more choice each time, until
Lichess reports a broadcast's visibility.

## Where
- `crates/kchess-page-watch/src/broadcasts/organise.rs`: `WatchPage::adopt_my_rounds`,
  `EventDialog`, `EventDialog::new`, `EventDialog::form`
- `crates/kchess-contracts/src/types/broadcasts.rs`: `BroadcastFormFields`
