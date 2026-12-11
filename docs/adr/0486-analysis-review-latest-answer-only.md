# 0486. The review panel takes only the latest answer to a review request and to a practice list read or write

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The analysis page asks the core for a review of its main line (`request_review`), and reads and
writes the positions saved for practice, whose answers each carry the whole list. The core
answers these calls in any order. A request for the review of one game, answered after another
document took the board (a Lichess game is looked up first, so the answer can be slow), put that
game's review, or why it failed, on the new one. Two drills answered in quick succession left the
first answer's list, without the second answer.

## Decision
- `ReviewState::requests` numbers the review requests. Only the latest one's answer sets the
  review shown or the request's error, and putting another document on the board
  (`take_board`) invalidates it, so no answer in flight lands on the new document. A stored
  review in the answer is still remembered in the review store.
- `ReviewState::mistake_answers` numbers every read of the practice list and every write whose
  answer carries the list; only the latest answer replaces `ReviewState::mistakes`.

## Consequences
Every new call that answers with the review shown or the whole practice list must start a turn on
the matching epoch and check it before applying its answer, and every way of replacing the
board's document must invalidate `requests`; otherwise an older answer can overwrite a newer
state.

## Where
- `crates/kchess-page-analysis/src/review/mod.rs`: `ReviewState`
- `crates/kchess-page-analysis/src/review/actions.rs`: `request_review`, `save_player_mistakes`,
  `practice_mistakes`
- `crates/kchess-page-analysis/src/moves.rs`: `take_board`
- `crates/kchess-page-analysis/src/practice.rs`: `answer_mistake`
- `crates/kchess-page-analysis/src/session.rs`: `read_mistakes`
- `crates/kchess-ui-app/src/loading.rs`: `Epoch`
