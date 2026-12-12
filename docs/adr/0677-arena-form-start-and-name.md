# 0677. The arena form offers a start at least an hour ahead, rounded up, and edits the name without Lichess's " Arena"

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
- A set start must still be in the future when the form is sent: `form::future_start` refuses a
  start less than a minute ahead. Offering the next round hour by rounding down once offered
  15:00 at 14:59:50; the time passed while the form was being filled in, and the Create button
  refused the start (Linux CI, 2026-12-01).
- Across a daylight-saving change, an hour of real time ahead can land on a wall-clock time the
  clock skips.
- Lichess adds " Arena" to the name an arena is created with: "Club Night" comes back as
  "Club Night Arena". Sending that name back on an edit would make it "Club Night Arena Arena".

## Decision
- `next_round_hour` adds an hour of real time to now and rounds up to the hour in the zone, so the
  start it offers is a time the clock shows and at least an hour away. It is the default start of
  a new arena (`form::start_input`) and of an organised event (`crates/kchess-page-tournaments/src/organise.rs`).
- `given_name` strips a trailing " Arena" from an edited arena's name before filling in the form.
- The form's clock, increment, duration and wait choices are the domain's `ARENA_CLOCK_MINUTES`
  (through `clocks`, without 0), `ARENA_INCREMENTS`, `ARENA_DURATIONS` and `ARENA_WAIT_MINUTES`,
  the same lists the arena check (`crates/kchess-contracts/src/check/online.rs`) accepts.

## Consequences
A change to the default start must keep it far enough ahead to survive filling in the form, and
on a time the clock shows. A change to how Lichess names arenas changes `given_name`.

## Where
- `crates/kchess-page-tournaments/src/create.rs`: `next_round_hour`, `given_name`, `clocks`, `CreateArena::new`
- `crates/kchess-page-tournaments/src/form.rs`: `start_input`, `future_start`
- `crates/kchess-domain/src/misc/constants.rs`: `ARENA_CLOCK_MINUTES`, `ARENA_INCREMENTS`, `ARENA_DURATIONS`, `ARENA_WAIT_MINUTES`
