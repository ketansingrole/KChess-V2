# 0253. A contract argument is parsed by its type's `Deserialize`; there is no separate check

Status: Accepted, 2026-12-10.

## Context
A core method's arguments arrive as JSON. Each argument type had a `Validate` implementation,
called after the value was read: the same types also derived `Deserialize`, so
`serde_json::from_value`, a field of another type or a frontend could make a value no check had
seen, and every caller had to remember to call `validate`. The refusals a player reads
(`Invalid move.`, `Enter a valid Lichess username.`) belonged to `Validate`, and many of them
depend on where in the value the decoder stopped (`check::decode`'s path messages).

The argument decoder (`check::decoder`, `Sent`) reads JSON as the validators it replaced read it,
and the rules corpus (`crates/kchess-domain/tests/rules_corpus.rs`) pins the answers that follow:

- `null` at the top is an argument not given (`undefined` in a message): an optional argument
  takes it as absent (`deserialize_option`), nothing else accepts it, and its refusal names it
  `undefined`. Inside a value, `null` is a value, which an optional field refuses as it refuses any
  other wrong type: a field not given is left out. `decode_property` reads a property that is not
  there as an argument not given.
- A number is read as a float first, as a JavaScript number is, so a whole number is an integer
  however it was written (`7.0` as `7`) and integer fields accept a number a frontend wrote from a
  float. Beyond `Number.MAX_SAFE_INTEGER` (2^53 − 1) an integer is not exact, so it is read as a
  float, which integer fields refuse.
- A list read as a struct or a map is an object of its indices (`"0"`, `"1"`, …), as `Object.keys`
  sees it, never a struct by position (see ADR 0450, `typeof`).
- An error's path is empty when the value itself was rejected: a missing or unknown property is
  reported at the object that lacks or has it, not at the property. `refusal`'s `messages` are
  keyed by that path.

Before `as_contract` read the session's values through the contract's check, the whole floats the
puzzle session writes (`1500.0`) were refused by the contract's integer fields, so a ladder never
reached the core.

## Decision
An argument type's `Deserialize` is its check. There is no `Validate` trait.

- A checked type implements `TryFrom<Value>` with its rules and messages, and `parsed!` makes its
  `Deserialize` read the value as sent and call it. The value as sent is taken whole through
  `kchess_domain::decode::as_sent`: the argument decoder (`check::decoder`) hands over the JSON
  it was given, without its own reading of numbers and nulls, and any other deserializer the
  value it holds, so a check reads exactly what the caller sent, as it did when it was called on
  the JSON.
- A type whose check reads its own shape first (`ViewPreference`, the domain's
  `SessionDocument`) derives it under `#[serde(remote = "Self")]`, which makes the derived reader
  an inherent function; `shaped!` adds the trait impls around it, and `#[schemars(rename = …)]`
  keeps its name in the wire schema. An argument with fields reads its shape as its fields type
  instead ([0254](0254-argument-fields-are-made-through-their-check.md)).
- A string-literal union whose refusal is its own message is declared with `refused "…"`
  (`union!`, `wire_enum!`), or `refused` alone for serde's list of its values.
- A type the check would make different from what the core answers or keeps is not checked in
  place: a theme file is read as `check::ThemeFile`, and the domain's `OnlineOptions` crosses as
  `check::OnlineGameOptions`, which the orphan rule would otherwise forbid.
- `check::check::<T>` reads an argument as `T`; `typed` in `core_api!` is that call.
- A newtype argument keeps its field private (`text!`, `list!`, `number!`, `value!`,
  `Bounded`): its `new` runs the same check and answers the core's refusal, so a frontend
  cannot make one the core would refuse.
  `calls::build(|| Ok(calls::X { id: TeamId::new(id)?, .. }))` makes a call from them; a
  `Result<C, CoreError>` is itself a call that answers the refusal without reaching the core, and
  `CoreCall::made` gives the call inside it (the scripted core answers that one).

The wire schema is unchanged: `JsonSchema` is still derived from the same serde attributes.

The Puzzles page turns the domain puzzle session's values into contract arguments by writing them
to JSON and reading them through `check::check` (`as_contract`), as the core reads what is sent to
it, so a whole number serde writes as a float (a rating `1500.0`) reads as the integer 1500.
- A refusal's message is chosen in this order (`check::decode`, `refusal`): the message the
  type names for the keys of the rejected value's path (`messages`, with `[]` for any list
  position); else a refusal raised by a nested type, prefixed by the path when it is not at the
  top (`speeds[0]: …`); else the decoder's own text, prefixed by the path. The rules corpus
  (`crates/kchess-domain/tests/rules_corpus.rs`) pins these messages: each type answers the cases
  recorded for the validator it replaced, so changing the order or a type's `messages` changes
  recorded answers.
- `check::Fen` reads a FEN only as text (refused as "Invalid position." otherwise): whether it is
  a valid position is left to the method, because it may depend on another argument (the
  variant whose rules the position follows, `analysis_position`). `check::Position` is the
  standard-chess position checked in full.

## Consequences
Nothing reads an argument type from JSON without its check: the client reading an answer, the
store reading the settings, a page reading its own form. A stored setting that no longer passes
its check is read as its default. A new argument type writes `TryFrom<Value>` and `parsed!`, not
a `Deserialize` derive.

Changing how the decoder reads `null`, numbers or lists, or where it places a missing property's
error, changes recorded answers in the rules corpus.

## Where
- `crates/kchess-contracts/src/check.rs`: `check`, `parse`, `parsed!`, `shaped!`, `text!`,
  `list!`, `number!`, `value!`
- `crates/kchess-contracts/src/api.rs`: `build`, `CoreCall` for `Result<C, CoreError>`
- `crates/kchess-contracts/src/check/decoder.rs`: the value as sent (`AS_SENT`)
- `crates/kchess-domain/src/decode.rs`: `as_sent`
- `crates/kchess-domain/src/wire.rs`: `refused`
- `crates/kchess-domain/src/games/session.rs`: `SessionDocument`
- `crates/kchess-page-puzzles/src/train.rs`: `as_contract`
- `crates/kchess-contracts/src/check.rs`: `decode`, `refusal`, `Fen`, `Position`,
  `analysis_position`
- `crates/kchess-contracts/src/check/decoder.rs`: `Sent` (`deserialize_any`, `deserialize_option`,
  `deserialize_struct`, `deserialize_map`, `unexpected`), `MAX_SAFE_INTEGER`, `decode_property`,
  `Error`
- `crates/kchess-page-puzzles/src/tests/mod.rs`:
  `the_sessions_whole_floats_reach_the_core_as_integers`
