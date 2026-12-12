# 0667. A Lichess link imported onto the analysis board opens as Lichess shows it, and a fetch the player dismissed is dropped

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The analysis board's import dialog takes a Lichess game or study link and fetches it, which can
take a while. A Lichess game link names the side to face and may name a move; with no
move, Lichess opens the game at its start. The player can dismiss the dialog (Cancel, Escape or a
click outside) or start another import while a fetch is still on.

## Decision
- A game link opens facing as linked, at the move linked, and at the start when the link names no
  move, as Lichess does (`AnalysisPage::import_game`). A study chapter opens as the study shows it
  (`AnalysisPage::import_study`).
- Each fetch carries its own turn (`import_turn`). Its answer is opened only while it is still the
  import waited for and the dialog is open (`AnalysisPage::import_fetched`); Cancel drops the
  pending turn. An answer nobody waits for any more is dropped.

## Consequences
A new way to dismiss the dialog or start an import must leave the pending turn so a late answer
cannot replace the board. Opening a linked game somewhere other than Lichess would open would
surprise a player who pasted the link.

## Where
- `crates/kchess-page-analysis/src/import.rs`: `AnalysisPage::open_import`,
  `AnalysisPage::import_game`, `AnalysisPage::import_study`, `AnalysisPage::import_fetched`
- `crates/kchess-domain/src/pasted.rs`
