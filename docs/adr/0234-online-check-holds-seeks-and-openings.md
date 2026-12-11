# 0234. While Lichess is asked for a game in progress, a seek is refused and a game asked for waits

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
After signing in, the app asks Lichess for a game in progress. The core reports that check over
before it answers it. In the core a check cancels a game being opened, and an opening cancels the
check. A seek begun during the check cut it short, and the check's end then put the page back to
its form while Lichess still held the seek. A game asked for by a link during the check was
either cancelled by the check or cancelled it, and the check's failure put the page back to its
form: the link showed the form, not its game (Linux stress run, 2026-12-06).

A check for a game in progress that fails with no game known is reported twice, by the call's
error (the page goes idle) and by the core's `Disconnected` report with no game, in either order.
When the report came second, the page went back to Disconnected: a Reconnect card with no game and
no way to start one (Linux CI, 2026-11-14, `a_seek_after_a_failed_check_for_a_game_shows`). The
late "check over" report likewise ended a seek begun after the check's answer while Lichess held
it (`KCHESS_TEST_JITTER=20`, 2026-12-02, `a_seek_is_cancelled_from_quick_pick`).

## Decision
`start` refuses a seek or challenge while the check is out: the phase is `Disconnected` and the
core's connection report says it is checking. A checking report left over once the phase moved on
(a finished game, idle) does not refuse. `open` keeps a game asked for during the check in
`Model::opening` and makes no call; `Model::checked` opens it once the check answers, whatever
the answer. A seek made after the core reported the check over but before its answer came stays
seeking when the answer arrives. When the check found a game, the game asked for is still asked
for, and the core's refusal of it leaves the found game on the board.

`Run::read_connection` leaves a seek standing when an idle report ends a check; an idle report
ending anything else (a sign-out) still ends the seek. A `Disconnected` report for the game lane
with no game known, while the page is idle or disconnected, leaves the page idle; one naming a game
still asks to reconnect to it, and one during a seek still ends the seek.

## Consequences
Nothing that cancels the check or is cancelled by it goes out while it is out. A seek tried during
the check is refused, not queued. Each check's answer is about that check alone: the game asked
for is taken out of `Model::opening` when it is opened.

## Where
- `crates/kchess-domain/src/online_game.rs`: `start`, `open`, `Model::checked`, `a_seek_waits_for_the_check_for_a_game_in_progress`, `a_game_asked_for_during_the_check_opens_once_it_answers`, `a_game_asked_for_during_a_check_that_found_one_leaves_the_found_game`
- `crates/kchess-domain/src/online_game/model.rs`: `Model::checking`, `Model::opening`
- `crates/kchess-domain/src/online_game/events.rs`: `Run::read_connection`, `Run::checking`, `a_failed_check_with_no_game_leaves_the_page_idle`, `a_checks_late_report_leaves_a_seek_begun_after_its_answer`
