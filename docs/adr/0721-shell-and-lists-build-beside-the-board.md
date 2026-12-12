# 0721. The shell and the lists build beside the board, so whether a page has the keys is decided without it

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
`kchess-ui-nav` (the shell and the board pages' layout) and `kchess-ui-data` (the game and puzzle
databases, player search, downloads, rating history, Lichess activity and tournament rows) depend
on the design system (`kchess-ui`) and the app's services (`kchess-ui-app`). Every page waits for
them, and `kchess-ui-board` is the heaviest crate to compile: a crate that depended on it would
build only after it. [0714](0714-sounds-and-voice-crate-beside-the-board.md) records the same for
the sounds and voice. The reason was measured when the board's crates were split (2026-12-03):
each UI crate that depended on `kchess-ui-board` was one more crate built after it, one after
another, before any page could start. `BESIDE_THE_BOARD` keeps a reason for each crate:
`kchess-ui-nav` is the shell and the board pages' layout (a page's board is the page's),
`kchess-ui-audio` is sounds and voice (the board plays them), and `kchess-ui-data` is the lists and
databases (the board links to their players and its tests start them).

A board takes the arrows, Enter, Space and Escape and passes every other key on to its page, so a
page's keys reach it when the page is focused or when the focused element inside it is a board. The
shell (`kchess_ui_nav::page`) must ask this without calling the board.

## Decision
`kchess-ui-nav`, `kchess-ui-data` and `kchess-ui-audio` never depend on `kchess-ui-board`
(`BESIDE_THE_BOARD`, checked from `cargo metadata`), so they build side by side. Anything they need
from the board moves down into `kchess-ui` or `kchess-ui-app` first.

`page_has_keys` lives in `kchess-ui` beside `BOARD_CONTEXT`, the key context a board's element
carries while it has the keys, and tests the focused context for it instead of calling the board.
The board crate re-exports it.

## Consequences
A board must keep carrying `BOARD_CONTEXT` while it has the keys. The app registers its pages
(`page::set_registry`) and its workspace answers the shell's `Shell`, so the shell needs no board.
A dependency on the board in `crates/kchess-ui-data/Cargo.toml` or
`crates/kchess-ui-nav/Cargo.toml` fails the check.

## Where
- `tooling/xtask/src/boundaries/beside_board.rs`: `BESIDE_THE_BOARD`, `naming_the_board`,
  `the_shell_and_the_sounds_build_beside_the_board`
- `crates/kchess-ui-data/Cargo.toml`: `[dependencies]`
- `crates/kchess-ui-nav/Cargo.toml`: `[dependencies]`
- `crates/kchess-ui/src/keys.rs`: `BOARD_CONTEXT`, `page_has_keys`
- `crates/kchess-ui-board/src/board/mod.rs`: `pub use kchess_ui::keys::page_has_keys`
- `crates/kchess-ui-nav/src/page.rs`: `set_registry`
- `crates/kchess-ui-nav/src/shell.rs`: `Shell`
