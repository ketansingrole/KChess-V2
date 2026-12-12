# 0241. A real-time game on the board, protected or being opened is never replaced by opening another

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A real-time game's clock runs whether or not KChess shows it. A game can take the board while an
opening waits on credentials (another account's game, started as a challenge was being
accepted). A real-time game left by a dropped connection stays protected until it is verified
over, and attaching another would replace its protection with the other game's. A game can be
opened twice at once: on 2026-12-03 an accepted challenge's game was opened by the accept and by
the event stream's `gameStart`, the second opening cancelled the first, and the first caller
heard "Attachment cancelled." though the game came to the board.

## Decision
- `attach` answers at once, without a second opening, for a game already live or being opened
  (`attaching_game`).
- `attach_inner` refuses once credentials have loaded if a real-time game took the board
  meanwhile; that game stays, with its clock running.
- `open` refuses while a real-time game is live, or while another game than the one asked for is
  protected and not the board's.
- On the page, `OnlineState::accept` moves the board to an accepted real-time challenge
  (`prepare_for_game`) only when no real-time game is live on it (`live_game_on`): the core
  refuses to open another, and a board moved meanwhile dropped that game's moves until the core
  answered. When it did move the board and the core refuses the accept, it puts the board's
  earlier account, game id and status back, if the board still names the challenge; otherwise the
  board follows a game that never started and drops the one still on.

## Consequences
Every way to put a game on the board goes through `attach`, so these checks hold for all.

## Where
- `crates/kchess-core-lichess/src/lichess/online/session/sessions.rs`: `OnlineSession::attach`, `OnlineSession::attach_inner`, `OnlineSession::open`
- `crates/kchess-page-online/src/state/challenges.rs`: `OnlineState::accept`
- `crates/kchess-core/tests/core/facade_online_play.rs`: `a_live_games_calls_reach_lichess_until_it_is_left`,
  which checks that leaving the game (`cancelOnline`) reports the board as disconnected: the game
  stays protected until Lichess says it is over
