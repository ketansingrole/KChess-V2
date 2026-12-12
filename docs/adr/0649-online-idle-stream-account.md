# 0649. The idle event stream is kept for a tournament's player first, and an unknown tournament list leaves it as it is

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Only one account's event stream stays open while no game is played (`stayConnected`), and a
tournament's pairings arrive over it. Which account that should be depends on the tournaments the
core keeps as joined, a read that can fail. Read as an empty list, a failed read would name no
tournament player, and the stream of a player taking part in a tournament would close.

## Decision
`OnlineState::stay_connected` names the active account when it takes part in a tournament still
running, else the last such account, else the active account when challenges are wanted
(`receive_challenges`), else none. When the joined tournaments cannot be read, it asks for
nothing, and the stream stays as it was.

## Consequences
A tournament's pairings keep arriving even while another account is active or challenges are
turned off. A change must not treat a failed tournament read as an empty one.

## Where
- `crates/kchess-page-online/src/state/challenges.rs`: `OnlineState::stay_connected`
