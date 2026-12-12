# 0704. A change and a reopened session bring the analysis board's views up to date through one step

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Much of the analysis page follows the game on the board: its review, the practice of it, the
board, the engine, the cloud's evaluation and the novelty search. A reopened session once listed
its own steps and left out the review, which then showed only once the review queue's first
report, 10 s after launch, looked it up.

## Decision
`AnalysisPage::follow_game` brings every one of those views up to date. A change to the tree
(`AnalysisPage::changed`) and a session reopened at launch (`AnalysisPage::reopen`, then
`follow_game`, in `crates/kchess-page-analysis/src/lib.rs`) both go through it.

## Consequences
A new view that follows the board's game is added to `follow_game`, not to one of its callers;
a new way to put a game on the board calls it rather than listing the steps again.

## Where
- `crates/kchess-page-analysis/src/session.rs`: `AnalysisPage::follow_game`, `AnalysisPage::changed`, `AnalysisPage::reopen`
- `crates/kchess-page-analysis/src/lib.rs`: the session reopened at launch
