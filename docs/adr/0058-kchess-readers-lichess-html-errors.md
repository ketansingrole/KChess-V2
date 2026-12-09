# 0058. An HTML page from Lichess never becomes an error's detail

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
For some failures Lichess answers an HTML page rather than JSON: its 404 for unknown users, and its 429 as a line of text followed by a refresh tag to its rate-limit page.

## Decision
`error_detail` treats a body that starts with `<` or contains `<meta`, `<html` or `<!doctype` as a page and names the status instead (`not found`, `too many requests`, `unexpected page response`); a JSON body becomes the detail, cut to 250 UTF-16 units.

## Consequences
A change must keep recognising Lichess's 429 text-plus-refresh body as a page; the rules corpus (`crates/kchess-readers/tests/rules_corpus.rs`) pins the answers.

## Where
- `crates/kchess-readers/src/lichess.rs`: `error_detail`
- `crates/kchess-readers/src/lichess.rs`: `html_pages_never_become_detail`
