# 0419. Team writes are sent once, and a lost answer is settled from what Lichess holds

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A team write whose answer is lost or late may have been done. Sent again, Lichess refuses an
answer to a join request as gone and takes a message to the team as a duplicate (or sends it
twice), so KChess told the person a write failed when it had not. Found in the Lichess
simulation's team tests on 2026-12-03.

Lichess keeps a team message with `\n` line ends, whatever the sender sent. Reading a team's
messages (`GET /team/updates/{team}`) marks that page read for the account, as Lichess does
when the person opens it. This machine's clock and Lichess's may differ.

## Decision
Every team write (join, leave, kick, answer a request, message the team) is posted once and
never retried (`write`). When the outcome is unknown (`CoreError::may_have_been_done`):
- `answer_team_request` counts the answer as given once the request no longer waits in
  `GET /api/team/{id}/requests`.
- `message_team` counts the message as sent once the team's first page of messages holds one
  from the account with the same text, line ends made `\n` (`with_lichess_line_ends`) and
  trimmed, dated no earlier than `CLOCK_SKEW_MS` (five minutes) before it was sent.
Both go through `settle`, which says to check before trying again when Lichess cannot be read.

## Consequences
A write is never done twice by KChess. Settling a message marks the team's first page of
messages read for the account. The same text sent by the account within the clock allowance
before is taken as this message. A change to how Lichess stores message text must change
`with_lichess_line_ends`.

## Where
- `crates/kchess-core-lichess/src/lichess/teams.rs`: `write`, `answer_team_request`,
  `message_team`, `with_lichess_line_ends`, `CLOCK_SKEW_MS`
- `crates/kchess-core-lichess/src/lichess/settle.rs`: `settle`
- `crates/kchess-core/tests/support/lichess_sim_teams.rs`
