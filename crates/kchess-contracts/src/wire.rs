//! The wire schema: the shape of everything that crosses the core service's socket, as JSON
//! Schema (`docs/shared-core.md`, "The wire schema").
//!
//! Every method's arguments and answer (`core_api::METHODS`) and every event's payload
//! (`CoreEvent`) cross as JSON, and many of their types are `kchess-domain`'s. A change to one of
//! them (a field renamed, an enum's tag changed, a field that moved) can change that JSON without
//! any test failing: both sides of one build agree, and only a client and a service from different
//! builds read each other wrong. So the schema is checked in (`wire_schema.json`), next to the
//! code it is made from:
//!
//! - `tests/wire_schema.rs` fails when the types make another schema than the file holds, so a
//!   wire change shows up in review; `cargo xtask wire-schema` writes the file again on purpose.
//! - The protocol fingerprint a client and the service compare (`kchess_client::protocol`)
//!   includes the file, so two builds whose wire differs never share a core: the client that
//!   meets another build's service takes the version path instead.
//!
//! The schema is what `schemars` derives from the types and their serde attributes, as JSON
//! reads them (`read`) and, where that differs, as they are written (`written`). Descriptions,
//! defaults and examples are left out: a doc comment or a default value changes no shape.

use std::collections::BTreeMap;

use schemars::generate::SchemaSettings;
use schemars::transform::{RecursiveTransform, Transform};
use schemars::{Schema, SchemaGenerator};
use serde_json::{Map, Value, json};

use crate::CoreEvent;
use crate::core_api;

/// The schema as checked in: part of the protocol fingerprint. `tests/wire_schema.rs` holds it to
/// what the types make.
pub const SCHEMA: &str = include_str!("../wire_schema.json");

/// One argument of a method, with its schema.
pub struct ParamSchema {
    pub name: &'static str,
    pub optional: bool,
    pub schema: Schema,
}

/// One method's arguments and answer, with their schemas.
pub struct MethodSchema {
    pub name: &'static str,
    pub params: Vec<ParamSchema>,
    pub answer: Schema,
}

/// The wire schema this build's types make, as `wire_schema.json` holds it.
pub fn generate() -> String {
    let read = contract(SchemaSettings::draft2020_12().for_deserialize());
    let written = contract(SchemaSettings::draft2020_12().for_serialize());
    let mut schema = read.clone();
    // As written, only what differs from what is read: a field left out when empty, say.
    let mut differs = Map::new();
    for (section, entries) in &written {
        let mut changed = Map::new();
        for (name, entry) in entries.as_object().into_iter().flatten() {
            if read[section].get(name) != Some(entry) {
                changed.insert(name.clone(), entry.clone());
            }
        }
        if !changed.is_empty() {
            differs.insert(section.clone(), Value::Object(changed));
        }
    }
    schema.insert("written".into(), Value::Object(differs));
    let mut text = serde_json::to_string_pretty(&schema).unwrap_or_default();
    text.push('\n');
    text
}

/// The methods, events and the types they name, under one contract (read or written).
fn contract(settings: SchemaSettings) -> Map<String, Value> {
    let mut generator: SchemaGenerator = settings.into_generator();
    let methods = core_api::method_schemas(&mut generator);
    let events = CoreEvent::payload_schemas(&mut generator);
    let mut methods_out = BTreeMap::new();
    for method in methods {
        let params: Vec<Value> = method
            .params
            .into_iter()
            .map(|param| {
                json!({
                    "name": param.name,
                    "optional": param.optional,
                    "schema": shape(param.schema),
                })
            })
            .collect();
        methods_out.insert(
            method.name,
            json!({ "params": params, "answer": shape(method.answer) }),
        );
    }
    let events_out: BTreeMap<&str, Value> = events
        .into_iter()
        .map(|(name, schema)| (name, shape(schema)))
        .collect();
    let definitions: BTreeMap<String, Value> = generator
        .take_definitions(false)
        .into_iter()
        .map(|(name, schema)| match Schema::try_from(schema.clone()) {
            Ok(schema) => (name, shape(schema)),
            Err(_) => (name, schema),
        })
        .collect();
    let mut contract = Map::new();
    contract.insert("methods".into(), json!(methods_out));
    contract.insert("events".into(), json!(events_out));
    contract.insert("$defs".into(), json!(definitions));
    contract
}

/// `schema` without what changes no shape: descriptions, titles, defaults and examples.
fn shape(mut schema: Schema) -> Value {
    RecursiveTransform(|schema: &mut Schema| {
        for key in ["description", "title", "default", "examples"] {
            schema.remove(key);
        }
    })
    .transform(&mut schema);
    schema.to_value()
}
