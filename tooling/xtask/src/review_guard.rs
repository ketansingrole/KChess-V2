use crate::util::Result;
use serde_json::Value;

const VERSION_WITH_APPLE: &[&str] = &[
    "WAITING_FOR_REVIEW",
    "IN_REVIEW",
    "READY_FOR_REVIEW",
    "ACCEPTED",
    "PENDING_DEVELOPER_RELEASE",
    "PENDING_APPLE_RELEASE",
    "PROCESSING_FOR_APP_STORE",
    "PROCESSING_FOR_DISTRIBUTION",
];

const SUBMISSION_OPEN: &[&str] = &[
    "READY_FOR_REVIEW",
    "WAITING_FOR_REVIEW",
    "IN_REVIEW",
    "UNRESOLVED_ISSUES",
    "CANCELING",
    "COMPLETING",
];

fn data(answer: &Value) -> &[Value] {
    answer["data"].as_array().map_or(&[], Vec::as_slice)
}

fn attribute<'a>(item: &'a Value, name: &str) -> &'a str {
    item["attributes"][name].as_str().unwrap_or_default()
}

pub fn with_apple(versions: &Value, submissions: &Value) -> Option<String> {
    if let Some(version) = data(versions)
        .iter()
        .find(|v| VERSION_WITH_APPLE.contains(&attribute(v, "appStoreState")))
    {
        return Some(format!(
            "{} ({})",
            attribute(version, "versionString"),
            attribute(version, "appStoreState")
        ));
    }
    let submission = data(submissions)
        .iter()
        .find(|s| SUBMISSION_OPEN.contains(&attribute(s, "state")))?;
    let state = attribute(submission, "state");
    Some(match newest_version_off_the_store(versions) {
        Some(v) => format!(
            "{} ({}, its review {state})",
            attribute(v, "versionString"),
            attribute(v, "appStoreState")
        ),
        None => format!("A review submission ({state})"),
    })
}

fn newest_version_off_the_store(versions: &Value) -> Option<&Value> {
    data(versions)
        .iter()
        .find(|v| attribute(v, "appStoreState") != "READY_FOR_SALE")
}

fn read(path: &str) -> Result<Value> {
    let text = std::fs::read_to_string(path).map_err(|cause| format!("{path}: {cause}"))?;
    serde_json::from_str(&text).map_err(|cause| format!("{path}: {cause}"))
}

pub fn run(args: &[String]) -> Result {
    let [versions, submissions] = args else {
        return Err(
            "app-store-review needs the files of `asc versions list` and `asc review \
             submissions-list`."
                .into(),
        );
    };
    if let Some(version) = with_apple(&read(versions)?, &read(submissions)?) {
        println!("{version}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn versions(states: &[(&str, &str)]) -> Value {
        let data: Vec<Value> = states
            .iter()
            .map(|(version, state)| {
                json!({"type": "appStoreVersions", "id": version,
                       "attributes": {"versionString": version, "appStoreState": state}})
            })
            .collect();
        json!({ "data": data })
    }

    fn submissions(states: &[&str]) -> Value {
        let data: Vec<Value> = states
            .iter()
            .map(|state| {
                json!({"type": "reviewSubmissions", "id": "1",
                       "attributes": {"platform": "MAC_OS", "state": state}})
            })
            .collect();
        json!({ "data": data })
    }

    #[test]
    fn a_rejected_version_with_its_review_unresolved_is_with_apple() {
        assert_eq!(
            with_apple(
                &versions(&[("2026.11.3", "REJECTED")]),
                &submissions(&["UNRESOLVED_ISSUES"])
            )
            .as_deref(),
            Some("2026.11.3 (REJECTED, its review UNRESOLVED_ISSUES)")
        );
    }
}
