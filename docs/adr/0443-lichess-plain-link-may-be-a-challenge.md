# 0443. A plain Lichess link with no game behind it opens as the challenge it may name

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess gives games and challenges ids of the same shape: a plain `lichess.org/abcdefgh` names a
game or a challenge alike, and nothing in the link says which. A link pointing at a move (`#23`)
names a game. A challenge can only be read, and answered, with an account connected.

## Decision
A plain link is read as a game (`game_link`). The analysis board fetches it as a game
(`open_linked`, `open_exported_at`); when Lichess answers that it has no such game
(`ErrorKind::NotFound`), and the link named no move and an account is connected, the id is
followed as a challenge (`Unfetched::Challenge`, `Link::Challenge`) instead of saying the game
could not be opened. A link with a colour query (`challenge_link`) is a challenge from the start.

## Consequences
A pasted plain link costs one game fetch before it shows as a challenge. Without a connected
account a challenge link that is not a game is said not to open, since the challenge could not be
answered. Reading a plain link as a challenge first would cost every game link a challenge lookup.

## Where
- `crates/kchess-page-analysis/src/load.rs`: `open_linked`, `open_exported_at`, `Unfetched`, `open_fetched`
- `crates/kchess-domain/src/links.rs`: `game_link`, `challenge_link`
- `apps/gpui/src/links.rs`: `Pasted::Game`
