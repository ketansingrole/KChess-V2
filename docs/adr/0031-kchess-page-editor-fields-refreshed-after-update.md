# 0031. The editor refills its FEN box and selects once the update under way ends

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The FEN box and the selects need the window to be refilled, and a board event or a voice command does not bring one.

## Decision
`refresh_fields_soon` sets `stale_fields` and asks `kchess_ui::with_window` to refill them once the update under way ends, once for however many changes it makes.

## Consequences
Code that changes the position without a window must go through `refresh_fields_soon`, not refill the fields itself.

## Where
- `crates/kchess-page-editor/src/lib.rs`: `EditorPage::stale_fields`
- `crates/kchess-page-editor/src/lib.rs`: `EditorPage::refresh_fields_soon`
