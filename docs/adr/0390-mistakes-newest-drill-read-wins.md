# 0390. The mistakes trainer shows only its newest read or answer of the drills, and a tactic's first drill waits for the read that holds it

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The trainer's drills arrive three ways, each answer carrying the whole list: a read
(`calls::Mistakes`), an answer (`calls::AnswerMistake`) and practising one tactic from Insights
(`calls::PractiseTactic`, which adds that tactic's drills first). The core answers them in any
order. A read started before a drill was answered, arriving after the answer, showed the drill as
due again; a read started before a tactic's drills were added, arriving after, lacks them.

## Decision
- Each read, answer and tactic practice starts a turn of `Mistakes::items_reads`; only the newest
  turn's list replaces the drills.
- Practising a tactic sets `start_tactic`, and its first drill goes on the board
  (`Mistakes::start_pending`) from the first newest list that holds one. While the tactic's drills
  are still being added (`tactic_asked`), a read without them leaves `start_tactic` waiting; once
  they are in, a list with none of that tactic clears it and the overview says there is nothing of
  that kind to practise.
- When the tactic practice's own answer is no longer the newest, the trainer reads again, so the
  read it shows starts after the drills were added.

## Consequences
Every new way of changing the drills must start a turn of `items_reads`, or an older list can
overwrite it. The page may read the drills once more than it needs after a tactic practice.

## Where
- `crates/kchess-page-practice/src/mistakes.rs`: `Mistakes::items_reads`, `Mistakes::start_tactic`, `Mistakes::tactic_asked`, `Mistakes::reload`, `Mistakes::practise_tactic`, `Mistakes::start_pending`, `Mistakes::answered`
- `crates/kchess-ui-app/src/loading.rs`: `Epoch`
