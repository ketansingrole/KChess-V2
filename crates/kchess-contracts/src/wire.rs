use std::collections::BTreeMap;

use schemars::generate::SchemaSettings;
use schemars::transform::{RecursiveTransform, Transform};
use schemars::{Schema, SchemaGenerator};
use serde_json::{Map, Value, json};

use crate::CoreEvent;
use crate::core_api;

pub const SCHEMA: &str = include_str!("../wire_schema.json");

pub struct ParamSchema {
    pub name: &'static str,
    pub optional: bool,
    pub schema: Schema,
}

pub struct MethodSchema {
    pub name: &'static str,
    pub params: Vec<ParamSchema>,
    pub answer: Schema,
}

pub fn generate() -> String {
    let read = contract(SchemaSettings::draft2020_12().for_deserialize());
    let written = contract(SchemaSettings::draft2020_12().for_serialize());
    let differs = written_unlike_read(&read, &written);
    let mut schema = read;
    schema.insert("written".into(), Value::Object(differs));
    let mut text = serde_json::to_string_pretty(&schema).unwrap_or_default();
    text.push('\n');
    text
}

fn written_unlike_read(
    read: &Map<String, Value>,
    written: &Map<String, Value>,
) -> Map<String, Value> {
    let mut differs = Map::new();
    for (section, entries) in written {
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
    differs
}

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

fn shape(mut schema: Schema) -> Value {
    RecursiveTransform(|schema: &mut Schema| {
        for key in ["description", "title", "default", "examples"] {
            schema.remove(key);
        }
    })
    .transform(&mut schema);
    schema.to_value()
}
