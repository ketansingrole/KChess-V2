# 0549. JSON is read into typed records through the domain's `decode` building blocks

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
KChess reads JSON from Lichess's answers, the store's documents and the library documents the
domain checks. Picking each field from a `serde_json::Value` (`value["key"]`) reads a key many
times and spreads the rules for absent, null and odd-shaped values across every reader. Records
replace those reads, but serde's defaults differ from them:

- A plain `Option<T>` field with `#[serde(default)]` reads both an absent key and null as None;
  some readers must refuse a present null.
- Serde reads a struct from a JSON array too, field by field in order, where indexing an array
  by key (`value["key"]`) found nothing. A record replacing such a read would accept arrays the
  earlier reader did not.

The domain must stay pure (serde and serde_json alone), and it is the lowest crate that reads
JSON, so the building blocks cannot live in the core.

## Decision
`kchess_domain::decode` holds the building blocks, and the core's crates take them through
`kchess_core_base::decode`, which re-exports the module, so there is one copy.

- A field marked `#[serde(default, deserialize_with = "present")]` reads an absent key as None,
  and a present one as `T`, so null is refused unless `T` itself reads null.
- A `Loose<T>` field never fails: a value of another shape reads as None.
- `Object<T>`, `object` and `into_object` read a value as `T` only when it is a JSON object, and
  as None for anything else (an array included), as the `value["key"]` read they replace did.
- `read` reads a `Value` as `T`, or None when it does not have that shape.
- Unknown keys are ignored.

A record that replaces a reader picking fields from a `Value` is checked against that reader by an
oracle test: the test module `cases` varies a recorded input (`variants`: every key and item at
any depth removed or replaced by each of `odd_values`, which cover every JSON shape and the edges
readers check: empty, signs, fractions, lengths, numbers as text), and the test asserts the record
and the earlier reader agree on each.

## Consequences
A record replacing a `Value` read uses `object` or `Object` where the earlier read indexed by key,
and `present` where it refused null; otherwise it accepts inputs the earlier reader refused. The
oracle tests fail when a record reads a variation differently from the reader it replaced. New
blocks belong in the domain module, not in a core crate, so both sides keep sharing one copy.

## Where
- `crates/kchess-domain/src/decode.rs`: `Loose`, `Object`, `object`, `into_object`, `present`, `read`, `cases`
- `crates/kchess-core-base/src/decode.rs`
- `crates/kchess-domain/src/library.rs`
- `crates/kchess-domain/src/training/repetition.rs`
