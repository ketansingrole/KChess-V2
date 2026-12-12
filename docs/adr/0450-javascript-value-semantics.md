# 0450. JavaScript's value semantics are kept, in one module, where stored data and Lichess depend on them

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Stored documents, an earlier release's profile and Lichess's limits were all written or measured
by JavaScript, and the rules corpus pins the answers JavaScript gave. Checked on 2026-12-02, before
removing these semantics was considered, each one is still needed for a reason of its own, not as a
leftover of the TypeScript core:

- **Coercion.** An earlier release's profile, imported by `store::import`, holds whatever
  JavaScript wrote; it is read with `Number(…)`, `String(…)` and truthiness (`!v`, `!!v`).
- **Lengths.** Stored names and documents were limited in UTF-16 code units (`s.length`,
  `s.slice(0, max)`), and Lichess measures by the same units. Counting characters instead would cut
  what people already have differently. JavaScript's `slice` keeps a lone surrogate when a cut
  falls inside a pair; a Rust string cannot hold one, so the whole character is dropped.
- **Whitespace.** JavaScript's `\s` and `String.prototype.trim` match a set of characters that
  differs from Rust's `char::is_whitespace`.
- **`Math`.** `Math.round` rounds halves toward positive infinity, unlike `f64::round`, and keeps
  the sign of zero for −0.5 ≤ x ≤ −0. `Math.max` and `Math.min` return NaN when either side is NaN
  and order +0 above −0, where `f64::max` and `f64::min` drop the NaN. The rules corpus
  (`crates/kchess-domain/tests/rules_corpus.rs`) pins the answers they give; review figures depend on
  them bit for bit (ADR 0145).
- **Numbers as text and JSON.** `String(n)` writes the shortest round-trip digits in JavaScript's
  layout (plain up to 21 integer digits, `0.000…` down to 1e-6, otherwise exponent form with an
  explicit sign) and `NaN`, `Infinity`, `-Infinity`. `JSON.stringify` writes a whole number without
  a fraction (`3`, not `3.0`) and NaN and the infinities as `null`, and orders object keys as
  JavaScript does: canonical array indices (digits without a leading zero, below 2^32 − 1)
  ascending, then the other keys in insertion order.
- **`typeof`.** The validators the checks replaced tested `typeof value === 'object'` on a value
  that is not `null`, which holds of a list as well as an object; the rules corpus pins the
  answers that follow from accepting a list there.
- **Keyed objects.** `Keyed` is a JSON object read and written in its keys' order, every value a
  `V` (values by game id, by kind). A key read twice keeps its first place and its last value, as a
  JavaScript object does, because stored documents were written by JavaScript.
- **Arguments.** The rules corpus reads an argument as JSON carries it (`typed`): `undefined`
  properties left out, NaN, the infinities and binary data as `null`. The recorded suites called an
  optional argument's check with absent passing and null not (`optional`), and an empty tournament
  entry code meant none (`tournament_password`).
- **Stored rows.** A voice log row is stored as earlier builds wrote it: the words as
  `JSON.stringify` wrote them (a whole confidence without a fraction) and absent fields as NULL.

## Decision
Every crate takes these semantics from `kchess_domain::js` rather than keeping its own copy:
`is_space`, `trim`, `is_blank`, `utf16_len`, `slice_utf16`, `falsy`, `truthy`, `to_number`,
`string_to_number`, `to_string`, `number_to_string`, `round`, `max`, `min`, `number_to_json`,
`stringify`, `integral`, and the serde adapters `number`, `number::option` and `whole`, which write
whole numbers as JavaScript would for fields the core keeps as `JSON.stringify` wrote them (stored
documents, Lichess's answers).

`round` compares `x - floor` with 0.5, which is exact, rather than taking the floor of `x + 0.5`,
which rounds 0.49999999999999994 up to 1. `string_to_number` reads up to 15 plain ASCII digits
(`exact_plain_digits`) without the general parse: they are by far the common input, and any such
value is below 2^53, so the result is exact.

## Consequences
A change here changes stored documents, imported profiles and the rules corpus's answers; the
corpus fails when one of them moves. Replacing a function with its Rust counterpart (`f64::round`,
`f64::max`, `str::trim`, `chars().count()`, `f64::to_string`, `serde_json::to_string`) is such a
change. A new place that needs one of these semantics uses this module.

## Where
- `crates/kchess-domain/src/js.rs`: `is_space`, `trim`, `is_blank`, `utf16_len`, `slice_utf16`, `falsy`, `truthy`, `round`, `max`, `min`, `to_number`, `string_to_number`, `exact_plain_digits`, `to_string`, `number_to_string`, `number_to_json`, `stringify`, `property_order`, `array_index`, `number`, `integral`, `whole`
- `crates/kchess-core-store/src/store/import.rs`: its JavaScript conversions
- `crates/kchess-domain/tests/rules_corpus.rs`
- `crates/kchess-contracts/src/check.rs`: `is_object`, `max_chars`, `min_chars` (lengths in
  UTF-16 units)
- `crates/kchess-domain/src/games/session.rs`: the session documents' `whole` fields
- `crates/kchess-core-store/src/store/voice_log.rs`: `save_voice_attempt`,
  `tests::a_saved_phrase_is_stored_as_before`
- `crates/kchess-core-lichess/src/lichess/decode.rs`: `Text` (its `MAX` counts UTF-16 units, so
  one astral character counts twice)
- `crates/kchess-domain/src/keyed.rs`: `Keyed`
- `crates/kchess-domain/tests/corpus/misc.rs`: `typed`, `optional`, `tournament_password`,
  `validator`, `call` (each method's first argument is the sidecar of the values JSON cannot
  carry)
