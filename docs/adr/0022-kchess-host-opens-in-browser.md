# 0022. Frontends open only https pages, or plain http on 127.0.0.1

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
`openExternal` hands a URL to the system browser. The test servers listen on the loopback address `127.0.0.1` over plain http. A textual prefix check would treat `http://127.0.0.1.example.com/` or `http://127.0.0.1@example.com/` as local.

## Decision
`opens_in_browser` parses the URL and allows any `https://` page with a host, or `http://127.0.0.1`; anything with a login in it is refused.

## Consequences
Widening the rule must keep parsing, not prefix matching.

## Where
- `crates/kchess-host/src/lib.rs`: `opens_in_browser`
