# 0718. The online game chat is a dock over the page's bottom corner, its unread count kept outside drawing

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The chat sits beside a live game. Placed in the page's layout, opening it, closing it or a new
line arriving would push the board and clocks around mid-game. The unread count depends on
whether the chat is open and on how many lines it shows, but the dock is drawn from `render`,
which must not change the view's state (ADR 0296: `chat_dock` once marked the chat read while
drawing it).

## Decision
`OnlinePage::chat_dock` floats the chat absolutely at the bottom end corner, like a messenger
window, 320 px wide, over the game rather than beside it. It shows the opponent's room, and the
spectators' room only when the player asks for it (`chat_spectators`). `OnlinePage::read_chat`
counts every shown line as read while the chat is open; it is called where the lines or the
chat's state change (the page opening, the online state's updates, toggling the dock or the
spectators' room), so `chat_dock` and `OnlinePage::chat_unread` only read `chat_read`.

## Consequences
A new place that changes the chat's lines or whether it is open must call `read_chat`, or the
unread count goes stale. The dock covers a corner of the page while open.

## Where
- `crates/kchess-page-online/src/chat.rs`: `OnlinePage::chat_dock`, `OnlinePage::read_chat`,
  `OnlinePage::chat_unread`, `OnlinePage::chat_lines`
- `crates/kchess-page-online/src/lib.rs`: `OnlinePage::new`
