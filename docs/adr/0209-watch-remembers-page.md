# 0209. A watch restart reopens the page it was on, on a best effort

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
`cargo xtask app --watch` restarts the app after each change and sets `KCHESS_PAGE_FILE`, so the
app can note the page shown and open on it again. It is a development aid only.

## Decision
`PageExt::remember` writes the page's key to that file when the variable is set, and a failed
write is logged as a warning, not returned. `PageExt::remembered` reads it back.

## Consequences
A failed write only means the next restart opens on Home; nothing a player does depends on it.

## Where
- `crates/kchess-ui-nav/src/page.rs`: `PageExt::remember`, `PageExt::remembered`
- `tooling/xtask/src/app.rs`: `page_file`
