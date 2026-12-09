use serde_json::Value;

use kchess_domain::js;

pub mod events;

const DETAIL_UNITS: usize = 250;

pub fn error_detail(status: Option<f64>, error: Option<&Value>) -> String {
    let page = error.and_then(Value::as_str).is_some_and(|text| {
        text.trim_start_matches(js::is_space).starts_with('<')
            || ["<meta", "<html", "<!doctype"]
                .iter()
                .any(|tag| text.to_ascii_lowercase().contains(tag))
    });
    if page {
        match status {
            Some(404.0) => "not found".to_string(),
            Some(429.0) => "too many requests".to_string(),
            _ => "unexpected page response".to_string(),
        }
    } else {
        match error {
            None | Some(Value::Null) => String::new(),
            Some(value) => js::slice_utf16(&js::stringify(value), DETAIL_UNITS).to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

}
