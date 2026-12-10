# 0298. The find-a-game form asks Lichess AI games as a direct challenge, and keeps Start in view

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Lichess plays its computer as it plays a direct challenge: under the same clock rules (Blitz and
slower), not the public pool's (Rapid and slower). A game against Lichess AI is casual, and the
computer is the opponent, so neither a rating nor a player to challenge applies. The form's card
is never narrower than 340 px. Whom to play, set on a row of its own under the heading, pushed
Start below the fold of an 880 px window, and a long summary beside Start pushed Start out of the
card.

## Decision
- The form counts a Lichess AI game as direct (`direct = targeted || form.computer`) when it
  checks the clock (`can_play_online`) and explains a refusal (`limit_banner`).
- With Lichess AI chosen, the form leaves out Game type and Challenge a specific player
  (`OnlinePage::with_side_fields`), and its summary says Casual (`summary`).
- Whom to play is a row of pills beside the heading (`opponent_head`). The six time controls are
  laid out three to a row (`time_grid`), which fits the card's 340 px minimum. The footer's
  summary column shrinks and wraps (`flex_1`, `min_w_0`) before Start, which never shrinks
  (`form_footer`).

## Consequences
A change to which clocks Lichess allows its computer changes `direct`. A field added to the form
must keep Start on screen in an 880 px window; a narrower card minimum would need fewer time
controls per row.

## Where
- `crates/kchess-page-online/src/lib.rs`: `OnlinePage::form`, `OnlinePage::with_side_fields`, `summary`, `opponent_head`, `time_grid`, `limit_banner`, `form_footer`
- `crates/kchess-domain/src/records/time_control.rs`: `can_play_online`, `can_direct_challenge`
