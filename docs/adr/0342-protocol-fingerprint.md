# 0342. Two builds share a core only when their protocol fingerprints match, and the fingerprint covers every shape that crosses

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
KChess apps from different releases do not share a core (`docs/shared-core.md`, "Version
check"). A fingerprint of method and event names alone let two builds share a core when one
method's answer had changed shape (`clearRepertoireMisses`): the call went through and its
answer was unreadable. A type that kept its name but renamed a field did the same. A version
number raised by hand on each such change is forgotten. A Windows checkout may give
`kchess_contracts::wire::SCHEMA`'s source file CRLF line endings.

## Decision
`protocol` hashes (SHA-256, first 8 bytes in hex) the JSON schema of `Frame` (`frames`), every
method's name, parameters with their optionality and types, and answer type
(`kchess_contracts::core_api::METHODS`), the event names, the error kinds, and the wire schema
read line by line, so line endings change nothing. `hello` carries it; the service welcomes only
a matching one. The release itself (`release`, from `build.rs`) is sent alongside it to name
the app to update.

## Consequences
Any change to a frame's, method's or wire type's JSON shape, the doc comments on `Frame` and
its fields included (they are part of its schema), keeps builds before and after it apart, with
no version to raise. Builds of one release always agree. The tests in `protocol.rs` pin that
answer types, argument types, the wire schema and the frames each change the fingerprint, and
that line endings do not.

## Where
- `crates/kchess-client/src/protocol.rs`: `protocol`, `frames`, `fingerprint`, `Frame`
- `crates/kchess-client/build.rs`
