# 0129. Engine help stays off while a Lichess game is live, sought or not yet known to be over

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A real-time Lichess game may be running when KChess starts or its core restarts, and the core
cannot know until Lichess has answered whether one was left running. The core holds its own lock
on engine help: it says what help it lends (`online:assistance` reports, the `assistanceStatus`
call), and it keeps help locked as it starts, until a check for a game in progress answers. When
a check fails, nothing else in the core asks again.

The core's automatic game reviews are held by the same lock. The flag the online state hook
keeps (`Core::busy`) starts clear, so a core whose first call never checked for a live game (a
command line's first call) once ran reviews while the account was playing on Lichess.
A lookup is refused while help is held back. Just after an account is connected, the explorer's
lookup can go before the check for a game in progress has answered, so it is refused although no
game is running.

## Decision
The online state keeps the help the core last reported (`OnlineState::assistance`), starting
locked (`Assistance::Unverified`), and treats the core's lock as the one that counts, not its own
phase. After a failed check it schedules its own retry, and the network's return or a page's
Check again triggers one at once. The explorer remembers a refused lookup (`Refused`) and makes
it again once help is lent (`PositionExplorer::look_again`).

The core's reviews ask `Core::engines_blocked`, which is blocked when either that flag or the
online session's own check (`assistance_blocked`) says help is withheld.

## Consequences
The app must never unlock help on its own reading of the game's phase alone. A change to the
check must keep a failed check retried by the app, or help stays locked for good.

## Where
- `crates/kchess-page-online/src/state/mod.rs`: `OnlineState::assistance`, `resume_quietly`, `init`
- `crates/kchess-page-online/src/state/assistance.rs`: `OnlineState::pause`, `OnlineState::schedule_recheck`, `check_again`
- `crates/kchess-core/src/core.rs`: `Core::review_bridge`, `Core::engines_blocked`
- `crates/kchess-ui-board/src/testing.rs`: `follow_assistance`
- `crates/kchess-ui-explorer/src/lib.rs`: `PositionExplorer::subscribe`, `PositionExplorer::look_again`
