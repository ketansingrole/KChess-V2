# 0730. Stored JSON text keeps the bytes earlier releases wrote

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Stored documents were written by earlier releases as compact JSON text: keys in their order, whole
numbers without `.0`, no spaces. Every storage module reads and writes through one codec, so text
written again for an unchanged value must be the same bytes as before.

## Decision
`js_json` writes compact JSON with object keys in order, and writes a finite whole number below
9e15 as an integer, never with `.0`. `clean_name` keeps at most 120 UTF-16 units of the trimmed
study name, as the earlier releases counted.

## Consequences
A change to `js_json` or `clean_name` must keep the bytes of existing stored documents; the test
`stored_text_keeps_the_bytes_earlier_releases_wrote` holds the shape.

## Where
- `crates/kchess-core-store/src/store/json_codec.rs`: `js_json`, `clean_name`
