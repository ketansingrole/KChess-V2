//! The wire schema (`wire_schema.json`) is what this build's types make: a change to the JSON that
//! crosses the core service's socket shows up in review as a change to the file
//! (`kchess_contracts::wire`, `docs/shared-core.md`, "The wire schema").
//!
//! `cargo xtask wire-schema` writes the file again (`KCHESS_WRITE_WIRE_SCHEMA=1`). Run it when
//! you change a type that crosses the wire on purpose, and read its diff: a client and a service
//! from builds whose schemas differ no longer share a core.

#![allow(
    clippy::disallowed_types,
    reason = "tests write their fixtures as JSON"
)]

use std::path::{Path, PathBuf};

use kchess_contracts::wire;

fn schema_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("wire_schema.json")
}

#[test]
fn the_wire_schema_is_what_the_types_make() {
    let made = wire::generate();
    if kchess_host::env::var("KCHESS_WRITE_WIRE_SCHEMA").as_deref() == Some("1") {
        std::fs::write(schema_path(), &made).expect("written");
        return;
    }
    let on_disk = std::fs::read_to_string(schema_path()).expect("the wire schema");
    // A Windows checkout may give it CRLF line endings; the fingerprint reads it as compiled.
    let on_disk = on_disk.replace("\r\n", "\n");
    if on_disk != made {
        let first = on_disk
            .lines()
            .zip(made.lines())
            .position(|(was, is)| was != is)
            .unwrap_or_else(|| on_disk.lines().count().min(made.lines().count()));
        panic!(
            "The wire schema changed (wire_schema.json, from line {}): the JSON that crosses \
             the core service's socket is not what the file holds. If the change is meant, run \
             `cargo xtask wire-schema` and commit the file; a client and a service from builds \
             whose schemas differ no longer share a core.",
            first + 1
        );
    }
    assert_eq!(
        wire::SCHEMA.replace("\r\n", "\n"),
        made,
        "the compiled schema is the file's"
    );
}

/// The schema covers every method and every event, so none crosses unrecorded.
#[test]
fn every_method_and_event_is_in_the_schema() {
    let schema: serde_json::Value = serde_json::from_str(&wire::generate()).expect("JSON");
    for method in kchess_contracts::core_api::METHODS {
        assert!(
            schema["methods"].get(method.name).is_some(),
            "{} is not in the wire schema",
            method.name
        );
    }
    for name in kchess_contracts::CoreEvent::NAMES {
        assert!(
            schema["events"].get(*name).is_some(),
            "{name} is not in the wire schema"
        );
    }
}

/// Each type in the schema has a name of its own. Two types of one name are told apart by a number
/// in the order they are met, so adding a method could renumber them and make a diff of the file
/// say a type changed that did not: name one of them with `#[schemars(rename = "…")]`.
#[test]
fn no_two_types_share_a_name() {
    let schema: serde_json::Value = serde_json::from_str(&wire::generate()).expect("JSON");
    let numbered: Vec<&String> = schema["$defs"]
        .as_object()
        .expect("types")
        .keys()
        .filter(|name| name.ends_with(|c: char| c.is_ascii_digit()))
        .collect();
    assert!(numbered.is_empty(), "types sharing a name: {numbered:?}");
}
