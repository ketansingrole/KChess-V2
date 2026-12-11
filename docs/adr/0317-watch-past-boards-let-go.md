# 0317. A TV channel's earlier-game boards live only while the channel lists the game

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
`Previously on this channel` shows a small board for each earlier game. Kept by game id, a channel
left on for hours added one board per game and never let one go.

## Decision
`Live::past_games` drops the board of every game the channel's latest frame no longer lists before
it draws the rest.

## Consequences
A game that leaves the list and comes back gets a fresh board; the boards held never outnumber the
games listed.

## Where
- `crates/kchess-page-watch/src/live.rs`: `Live::past_games`
