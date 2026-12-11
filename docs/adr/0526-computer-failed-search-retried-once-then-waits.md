# 0526. A failed computer search is searched again once, after an engine check; a second failure waits for Try again

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The computer's move comes from an engine search, which can fail. A missing engine explains a
failure, and once it is found the game can go on. But an engine can report ready and still fail
every search: searching again whenever it reports ready would then search forever.

## Decision
- When a search fails (`Effect::Failed`), the page checks the engine again (`check_engine`); the
  check resumes the game once the engine answers ready, which searches again. That one search
  again is marked in `ComputerPage::retried`.
- A second failure in a row sets `ComputerPage::stalled`: the computer does not search
  (`computer_turn` returns) until the player presses Try again (`try_again`) or acts (a move, a
  takeback, a new game: `Effect::ComputerTurn`), which clears both.
- A search that answers clears `retried`; an engine check that finds the engine missing clears
  both, since the missing engine explains the failures.

## Consequences
A change to the failure path must keep a bound on searches the player did not ask for: an engine
that reports ready yet keeps failing costs one extra search, then shows Try again.

## Where
- `crates/kchess-page-computer/src/lib.rs`: `ComputerPage::retried`, `ComputerPage::stalled`
- `crates/kchess-page-computer/src/search.rs`: `ComputerPage::perform` (`Effect::Failed`,
  `Effect::ComputerTurn`), `ComputerPage::computer_turn`, `ComputerPage::search_finished`
- `crates/kchess-page-computer/src/page.rs`: `ComputerPage::engine_checked`,
  `ComputerPage::try_again`
