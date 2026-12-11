# 0162. Lesson steps are judged in the domain, mate steps by an exhaustive solver held to three moves

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Practice → Lessons and Endgames play the courses in `crates/kchess-domain/data/lessons.json`. A
step is read, followed (`line`: your moves alternate with scripted replies), solved (`mate`: force
mate within a few moves), walked (`visit`: your pieces reach marked squares while the other side
stands still) or played out against the engine (`play`, with a goal). Only `play` steps need
Stockfish; every other step must work without an engine.

The forced-mate search is exhaustive: it tries every move and every reply. It is cheap to a depth
of three moves; a test that let `status` search a defence one move deeper took minutes.

In a `visit` step the other side never moves, so after your move the turn is handed back to you.
A position with the other king in check while it is your move cannot exist.

In `play` goals, material lost is easy to misjudge mid-exchange: a capture you take straight back,
or a promotion the opponent takes back at once, is not a loss.

## Decision
- `status`, `try_move` and `hint` judge every step kind in `kchess-domain`. The opponent's reply in
  a `mate` step comes from the built-in solver (`best_defence`: the defence that delays mate
  longest, the first in UCI order on a tie, and any reply that escapes mate beats all of them), and
  its hint from `quickest_mate`. `line` replies are the scripted moves. `play` steps leave the reply
  to the engine (`Status::engine`).
- `problems` holds `mate` tasks to 1 to 3 moves and requires each to mate in exactly its moves.
- A `visit` move hands the turn back (`your_move_again`); a move that gives check is refused.
- In `replay`, material is judged only after your own moves, so a capture you take straight back is
  no loss. Promotions add material, so only a drop below the starting material counts as lost
  (`Replay::lost_material`). In `play_status` the opponent's net gain is judged with the opponent to
  move, when your reply could not yet take back what was lost.
- A reading step (`Task::Read`) faces the board towards the side its chapter's exercises are played
  for, the nearest playable step after it (else before it), not whoever is to move in its
  position: a mate shown as a reading has Black to move, yet White gave it (`Lesson::player`).
- A `visit` step whose moves left cannot finish the walk has no hint: the domain's `hint` gives
  none, and the engine is not asked, because Stockfish plays chess, not walks
  (`Lesson::show_hint`).

## Consequences
Raising the three-move limit for `mate` tasks, or letting `status` search past what a task has
left, makes a step's status take minutes. Any change to how material is judged must keep a
recapture and a promotion taken straight back from counting as a loss
(`a_promotion_taken_straight_back_is_not_a_loss`). The frontend (`crates/kchess-page-practice/src/lesson.rs`)
must not add its own judging: it asks the domain.

Orienting a reading by its own side to move turns the board around between a reading and the
exercise it introduces. Falling back to the engine for a `visit` hint would suggest moves that
are not part of the walk.

## Where
- `crates/kchess-domain/src/training/lessons.rs`: `status`, `try_move`, `hint`, `replay`, `play_status`, `mates_within`, `best_defence`, `quickest_mate`, `your_move_again`, `step_problems`
- `crates/kchess-page-practice/src/lesson.rs`
- `crates/kchess-page-practice/src/lesson.rs`: `Lesson::player`, `Lesson::show_hint`
