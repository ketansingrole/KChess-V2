#![allow(
    clippy::disallowed_types,
    reason = "the corpus holds its arguments and answers as JSON"
)]

use kchess_readers::lichess::{error_detail, events};
use kchess_testkit::rules_corpus;
use serde_json::{Value, json};

const METHODS: [(&str, usize); 2] = [("validateOnlineEvent", 203), ("lichessError", 200)];

fn arg(args: &[Value], i: usize) -> Option<&Value> {
    args.get(i).filter(|v| !v.is_null())
}

fn dispatch(method: &str, args: &[Value]) -> Result<Value, String> {
    match method {
        "validateOnlineEvent" => match arg(args, 0) {
            None => Ok(Value::Null),
            Some(raw) => events::validate(raw)
                .map(|event| event.unwrap_or(Value::Null))
                .map_err(|said| said.english()),
        },
        "lichessError" => match arg(args, 0).and_then(|response| response.get("status")) {
            Some(status) => Ok(json!({
                "status": status,
                "endpoint": arg(args, 2).and_then(Value::as_str).unwrap_or(""),
                "detail": error_detail(status.as_f64(), arg(args, 1)),
            })),
            None => Err("response.status must be a number".into()),
        },
        _ => Err(format!("unknown rules method {method}")),
    }
}

fn call(method: &str, args: &str) -> Result<String, String> {
    let args: Vec<Value> = serde_json::from_str(args).map_err(|e| format!("serialization: {e}"))?;
    let answer = dispatch(method, &args)?;
    serde_json::to_string(&answer).map_err(|e| format!("serialization: {e}"))
}

#[test]
fn the_lichess_readers_answer_as_recorded() {
    let mut counts = METHODS.map(|(method, _)| (method, 0));
    let mut differ = Vec::new();
    for case in rules_corpus::cases().unwrap() {
        let Some(count) = counts.iter_mut().find(|(name, _)| *name == case.method()) else {
            continue;
        };
        count.1 += 1;
        let actual = rules_corpus::digest(&call(case.method(), case.args()));
        differ.extend(case.differs(&actual));
    }
    assert_eq!(counts, METHODS, "the corpus's cases of each method");
    assert!(differ.is_empty(), "answers changed:\n{}", differ.join("\n"));
}
