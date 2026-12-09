# 0071. Reading positions from pictures and books lives in its own crate beside the board crate

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Reading a position from a picture of a board (`picture`) and reading a chess book's pages with their diagrams (`book`) pull in the picture recogniser (`kchess-recognise`) and the PDF renderer (`kchess-books`). Only the app uses them: pasting or dropping a picture, the editor, and the Books page.

## Decision
They sit in `kchess-ui-reader`, beside `kchess-ui-board` rather than in it.

## Consequences
No page crate that depends on the board crate waits for the recogniser or the PDF renderer to build. Moving this code into the board crate would put both on the build path of every page crate.

## Where
- `crates/kchess-ui-reader/src/lib.rs`: crate root
