# 0128. A restarted core or a newly connected account checks for a live game afresh

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A restarted core has attached no game and joined no stream, and counts its sessions from the
start, so the old core's state epoch would drop every report it sends; the old connection's
events all arrive before the reconnect. A move pending on the old core must not be replayed.
When an account is connected, a seek begun before the core's first report cut the check short,
and the check's end put the page back to its form while Lichess still held the seek. A resume
ends by opening the stream of the account the core last kept it for, so after a connect the
previous account's stream opened once more only to be replaced.

## Decision
On `Reconnected` the state epoch is reset to zero, a game being played, sought or disconnected
goes back to checking, and Lichess is asked again as on startup. On `account_connected`, when no
game is played or sought, the state enters checking at once and the resume first closes the idle
event stream (`resume_quietly` with `quiet_first`). A game on the board stays.

## Consequences
The reset must happen before the new core's first report is read.

## Where
- `crates/kchess-page-online/src/state/mod.rs`: `init`, `account_connected`, `resume_quietly`
