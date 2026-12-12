# 0558. The wire schema is checked in, holds shapes only, and lists the written form only where it differs

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Every method's arguments and answer (`core_api::METHODS`) and every event's payload
(`CoreEvent`) cross the core service's socket as JSON, and many of their types are
`kchess-domain`'s. A change to one of them (a field renamed, an enum's tag changed, a field that
moved) changes that JSON without any test failing: both sides of one build agree, and only a
client and a service from different builds read each other wrong (`docs/shared-core.md`, "The
wire schema").

## Decision
- The schema `schemars` derives from the types and their serde attributes is checked in as
  `crates/kchess-contracts/wire_schema.json`, next to the code it is made from, and exposed as
  `kchess_contracts::wire::SCHEMA`.
- `crates/kchess-contracts/tests/wire_schema.rs` fails when the types make another schema than the
  file holds, so a wire change shows up in review; `cargo xtask wire-schema` writes the file again
  on purpose, running the test with `KCHESS_WRITE_WIRE_SCHEMA=1`, which writes the file instead of
  comparing it. A change to the wire is meant only when it is written this way and its diff read.
- The test reads the file with CRLF line endings made LF, as a Windows checkout may give it, and
  checks that the compiled `SCHEMA`, read the same way, is the file's (ADR 0342).
- Each type in the schema has a name of its own. `schemars` tells two types of one name apart by
  a number in the order it meets them, so adding a method could renumber them and make the file's
  diff say a type changed that did not. `no_two_types_share_a_name` fails on any numbered name;
  name one of them with `#[schemars(rename = "…")]`.
- The protocol fingerprint (`crates/kchess-client/src/protocol.rs`) includes `SCHEMA`, so two
  builds whose wire differs never share a core: a client that meets another build's service
  takes the version path instead.
- The schema holds the types as JSON reads them (deserialize), and under `written` only the
  entries whose serialized schema differs from the read one (a field left out when empty).
- Descriptions, titles, defaults and examples are stripped (`shape`): a doc comment or a default
  value changes no shape, so it must not change the fingerprint.

## Consequences
Any wire shape change needs the file regenerated and is visible in review. Editing a doc comment
or a default on a wire type changes neither the file nor the fingerprint. A reader of the schema
must look under `written` for the serialized form of a type and fall back to the read form.

## Where
- `crates/kchess-contracts/src/wire.rs`: `SCHEMA`, `generate`, `written_unlike_read`, `contract`,
  `shape`
- `crates/kchess-contracts/wire_schema.json`
- `crates/kchess-contracts/tests/wire_schema.rs`: `the_wire_schema_is_what_the_types_make`,
  `no_two_types_share_a_name`
