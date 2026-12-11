# 0326. The contracts' argument-check refusals are `Said`

Status: Accepted, 2026-12-10.

## Context
After ADR 0325 the last English a player could read that KChess wrote itself was in the
contracts' argument checks (`crates/kchess-contracts/src/check.rs` and `check/`): some 190
refusals such as "Searches are limited to 100 characters." A page showed such a refusal as it
came, in English, whatever the language.

## Decision
- **A refusal is a `Said`.** `check::Refusal` is `Said`; every refusal is an entry of the core's
  catalog (`crates/kchess-domain/src/said/`, en-GB, de and ar), named `check-…`, and a check
  returns it. `CoreError::new` takes it as it is, so a refused call reaches the app with its id
  and the app writes it in the language shown.
- **A malformed call says what was expected.** The fallback refusals ("Invalid value at `path`:
  expected …", "Invalid argument count for `method`") are entries with arguments; the expected
  form ("a name", "one of white, black", "at most 100 characters") is passed as text, because it
  describes the wire, not the player's choice.
- **A refusal crosses serde as a `Said`.** Since an argument's check is its type's
  `Deserialize`, a refusal leaves through `serde::de::Error::custom`, which carries only text.
  `kchess_domain::said::refused` keeps the `Said` beside the error on the thread and the
  contracts' decoder takes it back when the text matches, so a refusal deep in an argument keeps
  its id ("`speeds[0]`: Invalid variant." is `check-refused-at` around `check-invalid-variant`).
  A wire enum names its refusal by id (`refused crate::said::CHECK_INVALID_VARIANT`).
- **Text from a library stays data.** A serde or decoder error is wrapped in `Said::data`
  (`check::serde_refusal` puts the path in front of it); the boundary test for data written in
  the core already refuses a literal or `format!` there.
- **The log keeps English.** `refused_arguments` logs a refusal's English text, and the rules
  corpus and the calls corpus compare English, so their recordings did not change.
- **A boundary test covers the checks.** The test that reads `kchess-domain`'s literals reads
  `check.rs` and `check/` too and fails on a sentence a player would read; the checks list no
  data of their own.

## Consequences
- Every message KChess writes for a player now has an id; only text from Lichess, Chess.com,
  libraries and the player stays as written.
- A new argument check needs catalog entries in three languages before it can refuse.
