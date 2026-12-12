# 0130. The live game sounds, opens and warns as lichess.org does

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Players come from lichess.org and expect its cues. Lichess plays a sound when the halved clock
shows a berserk landed, sounds a game that ends while played as it ended for the player (an
aborted one, with no result, only notifies), takes a player to the board on a pairing or an
accepted challenge, and asks before leaving a real-time game (`beforeunload`), whose clock runs
on whether or not the page stays open. Lichess allows no chat in kid mode. The Board API cannot
play some games, such as one started on another device.

## Decision
The online state plays the berserk and ending sounds, opens the Online page on a game start that
is real-time and board-compatible, reports `live_game_on` for a real-time game played or
disconnected so quitting asks first, and turns chat off in kid mode or when the setting is off.

## Consequences
A cue changed here should match what lichess.org does.

## Where
- `crates/kchess-page-online/src/state/mod.rs`: `OnlineState::transition`, `OnlineState::sync_phase`, `OnlineState::receive`, `OnlineState::live_game_on`, `OnlineState::context`
- `apps/gpui/src/menu.rs`: `unless_leaving_a_game` (asks before quitting or closing a window
  while `live_game_on`: the clock keeps running on Lichess once KChess is gone, and the game is
  lost on time)
- `crates/kchess-page-online/src/chat.rs`: `OnlinePage::chat_dock` (shows no chat when
  `lichess_forbids_chat`, the account's kid mode), `LICHESS_QUICK_MESSAGES` (the quick messages
  lichess.org offers)
- `apps/gpui/src/e2e/shell.rs`: `quitting_during_a_live_game_asks_first` (the quit key asks while a
  game is live, and answering Cancel leaves the app open)
