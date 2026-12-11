# 0254. An argument with fields is a checked newtype over a public fields type

Status: Accepted, 2026-12-10.

## Context
[0253](0253-contract-arguments-are-parsed-by-their-deserialize.md) made every contract argument
read from JSON pass its check, and made single-value arguments newtypes only their check makes.
Arguments with named fields (`AiRequest`, `ReviewRequest`, `BroadcastForm`, `StudyCommand`, …)
kept public fields, so a frontend could still build one the core would refuse and send it: the
refusal came back from the core, or, for a type the core reads without re-checking, not at all.
These types are also edited field by field: pages fill a form, tests change one field, and the
core's own code builds intermediate values (a query of zero days, a crazyhouse search without
its position) that are never sent.

## Decision
An argument with fields `X` is `pub struct X(pub(crate) XFields)`: a `#[serde(transparent)]`
newtype over `XFields`, which keeps the public fields (or variants), the serde attributes and
`#[schemars(rename = "X")]`, so the wire shape and the schema are unchanged.

- `value!(X: XFields)` gives `X::new(fields) -> Result<X, CoreError>`, which writes the fields as
  JSON and runs `X`'s `TryFrom<Value>`, so the refusal is the core's message word for word;
  `get`, `into_inner`, and `Deref` to `XFields` read it.
- `X`'s `TryFrom<Value>` reads the shape as `XFields` and wraps it once its rules hold.
- A frontend fills `XFields` and checks where it sends:
  `calls::build(|| Ok(calls::Y { x: X::new(fields)? }))`.
- Core code that builds values no caller sent takes `&XFields`; a checked `X` reaches it by
  `Deref`.
- A type nested inside a checked one stays plain (`LichessEngineChoice`, `BroadcastInfo`,
  `BulkPair`): it is checked as part of its parent.
- `Settings` and `CoreSettings` are checked newtypes too, over `SettingsFields` (whose `core` is
  the plain `CoreSettingsFields`) and `CoreSettingsFields`. The app edits `SettingsFields`, field
  by field through `AppSettings::update`, and Undo, Restore defaults and the merge of a save
  (`SettingKey`) work on it; it is checked only where a save is sent. The core merges a save the
  same way and checks the result before it stores it, so the store writes only a checked
  `Settings`. Reading what an earlier release stored stays tolerant where it was: the settings
  row and a backup are read key by key (`settings_from_stored`), a key that is missing, of the
  wrong kind or no longer passes keeps its default, and the whole is then read through the check.
  `Settings::core` gives the checked `CoreSettings` inside a checked `Settings`, whose check
  includes the core settings' own.

## Consequences
A frontend cannot send an argument with fields that its check refuses: it gets the refusal
before the call leaves it. A new argument with fields is declared as `XFields` plus the newtype,
with `value!(X: XFields)`.

## Where
- `crates/kchess-contracts/src/check.rs`: `value!`
- `crates/kchess-contracts/src/types/`: each `XFields` and its newtype
- `crates/kchess-contracts/src/check/`: each `TryFrom<Value>` that reads `XFields`
