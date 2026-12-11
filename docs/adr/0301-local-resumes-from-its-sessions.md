# 0301. Over the board resumes from its sessions alone, and takes no move or new game before they are read

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The Over the board page keeps the board game and the chess clock in Game history, and the board
game resumes where it was left. Reading the whole library to find their places in history would
replay every played game. A move played before the saved game is read would be replaced by it
when the read comes in, and nothing is saved before then. A new game asked for while the read is
still on would ask about a game the read is about to replace. A saved game that could not be read
leaves the page refusing to save over the profile's copy.

## Decision
- `LocalPage::resume` restores the board game and both history places (board and clock) from
  their sessions alone: `HistoryPlace::new` takes the identity the session kept.
- `LocalPage::interactive` takes moves only once `SessionSaver::loaded`, at the latest position of
  a game that is not over; spoken and typed moves go through it too.
- `LocalPage::replace_game` waits for the read (`SessionSaver::when_read`), so the game asked
  about before a new one starts is the saved one.
- `LocalPage::start` opens the saver (`SessionSaver::open`): after a saved game that could not be
  read, the new game is the players' and is saved from then on.
- The chess clock's session ends with the app: `LocalPage::end_clock` pauses it and saves it to
  history on quit.

The analysis board takes nothing another page puts on it before its saved session is read
(`when_read`, through `SessionSaver::when_read`), so what it shows is what the profile kept
rather than being replaced when the read comes in, and the question about unsaved analysis is
asked about the kept board. `board` makes the page now if it has not been shown
(`kchess_ui_nav::shell::made`), so analysis kept from an earlier run counts as unsaved work.
What runs after the read opens the page through `keeping_keys_since`, so keys the person has
given elsewhere while the read was on stay there.

## Consequences
A new way to change the board game must go through `interactive` or `when_read`, or it is lost to
the read. Finding a history place by reading the library would replay every played game.

## Where
- `crates/kchess-page-local/src/lib.rs`: `LocalPage::resume`, `LocalPage::interactive`, `LocalPage::replace_game`, `LocalPage::start`, `LocalPage::end_clock`
- `crates/kchess-ui-board/src/game/session.rs`: `SessionSaver::when_read`, `SessionSaver::open`
- `crates/kchess-ui-board/src/game/history.rs`: `HistoryPlace::new`
- `crates/kchess-page-analysis/src/load.rs`: `board`, `when_read`, `replace`, `replace_read`
