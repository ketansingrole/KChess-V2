mod games;
mod misc;
mod online_game;
mod records;
mod rules;
mod sessions;
mod sidecar;
mod theme;
mod trainer;
mod training;
mod voice;

use serde_json::Value;

pub type Out = Result<Value, String>;

const MAX_JSON_DEPTH: usize = 4096;

fn nesting_depth(json: &str) -> usize {
    let (mut depth, mut deepest, mut in_string, mut escaped) = (0usize, 0usize, false, false);
    for byte in json.bytes() {
        if in_string {
            match byte {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'[' | b'{' => {
                depth += 1;
                deepest = deepest.max(depth);
                if deepest > MAX_JSON_DEPTH {
                    return deepest;
                }
            }
            b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    deepest
}

pub fn call(method: &str, args: &str) -> Result<String, String> {
    if nesting_depth(args) > MAX_JSON_DEPTH {
        return Err("arguments nest too deeply".to_string());
    }
    let mut reader = serde_json::Deserializer::from_str(args);
    reader.disable_recursion_limit();
    let args: Vec<Value> =
        serde::Deserialize::deserialize(&mut reader).map_err(|e| format!("serialization: {e}"))?;
    reader.end().map_err(|e| format!("serialization: {e}"))?;
    let answer = dispatch(method, &args)?;
    serde_json::to_string(&answer).map_err(|e| format!("serialization: {e}"))
}

fn dispatch(method: &str, args: &[Value]) -> Out {
    type Group = fn(&str, &[Value]) -> Option<Out>;
    let groups: [Group; 9] = [
        rules::call,
        voice::call,
        training::call,
        records::call,
        misc::call,
        games::call,
        online_game::call,
        trainer::call,
        theme::call,
    ];
    groups
        .iter()
        .find_map(|group| group(method, args))
        .unwrap_or_else(|| Err(format!("unknown rules method {method}")))
}

pub fn variant(key: &str) -> Result<kchess_domain::variant::Variant, String> {
    if key.is_empty() {
        return Ok(kchess_domain::variant::Variant::Standard);
    }
    kchess_domain::variant::Variant::from_key(key).ok_or_else(|| format!("unknown variant {key}"))
}

pub fn side(name: &str) -> kchess_domain::color::Color {
    kchess_domain::color::from_name(name).unwrap_or(kchess_domain::color::Color::Black)
}

pub fn arg(args: &[Value], i: usize) -> Option<&Value> {
    args.get(i).filter(|v| !v.is_null())
}
