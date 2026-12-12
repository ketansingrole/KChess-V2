# 0628. A key Lichess names a value by is kept as Lichess sent it, known or not

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Lichess names speeds, perfs, variants and the like by string keys, and adds new keys over time.
A field typed as the KChess enum alone refuses a whole answer over one key it does not know. A
`#[serde(other)]` catch-all variant reads the answer but loses the key, which a player is shown
and which must be written back as it came. Some of these fields have always been a string that
is empty while unknown.

## Decision
- `Named<T>` holds either a value KChess knows (`Named::Known`) or the key as Lichess sent it
  (`Named::Other`), for any `T` with a wire key (`WireKey`, which every `union!` implements).
- On the wire it is the key alone, as `T` would be: a known key reads and writes exactly as `T`
  does, an unknown one is written back unchanged, and anything not a string is refused, as a
  `String` field would refuse it. Its schema is one of `T`'s keys or any other string.
- A `Named` is built from a key through `From`, which always makes a key `T` knows `Known`;
  equality and hashing compare the key, so two values naming the same key are equal however they
  were built.
- `Named::default` is the empty key: a field Lichess left out, read as the empty string it
  always was. `empty_as_none` writes an optional `Named` as its key and absence as the empty
  string, for fields that have always been a string empty while unknown.

## Consequences
A new Lichess key never fails an answer and survives a round trip; code that needs the meaning
asks `Named::known` and must handle `None`. Comparing `Named` values by anything but the key
would make a `Known` and an `Other` of the same key unequal.

## Where
- `crates/kchess-domain/src/named.rs`: `Named`, `WireKey`, `Named::known`, `empty_as_none`,
  `an_unknown_key_round_trips`, `a_key_that_is_not_a_string_is_refused_as_a_string_field_would_be`,
  `empty_is_absent`
