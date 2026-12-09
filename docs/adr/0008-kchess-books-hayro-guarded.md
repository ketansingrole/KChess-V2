# 0008. Books are read and drawn with hayro, and a panic in it is a refusal, not a crash

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
A chess book is a PDF read on this computer alone. Scanned books are pictures of pages, compressed as JBIG2 or CCITT, and `hayro` decodes both. A damaged file can make the PDF reader panic, and a damaged file must not take the app down.

## Decision
`Book::open` and `Book::render` run every `hayro` call inside `guarded`, which wraps it in `std::panic::catch_unwind`; a panic while opening is `Refusal::Unreadable`, a panic while drawing is `None`.

## Consequences
A replacement PDF library must still decode JBIG2 and CCITT scans. Every new call into `hayro` goes through `guarded`. Each page is parsed again from the bytes when it is drawn.

## Where
- `crates/kchess-books/src/lib.rs`: `crate`
- `crates/kchess-books/src/lib.rs`: `guarded`
