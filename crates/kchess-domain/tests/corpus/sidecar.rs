//! The sidecar of a recorded call: where `undefined`, NaN, the infinities and binary data sat in
//! its arguments, since JSON cannot carry them.

use serde_json::Value;

pub fn json_inputs(user: &[Value], sidecar: &Value) -> Result<Vec<Option<Value>>, String> {
    let Value::Array(entries) = sidecar else {
        return Err("the lossless sidecar is not a list".into());
    };
    let mut values: Vec<Option<Value>> = user.iter().cloned().map(Some).collect();
    for entry in entries {
        let at = entry
            .get("at")
            .and_then(Value::as_array)
            .ok_or("a sidecar entry has no path")?;
        let (arg, path) = segments(at)?;
        let kind = entry
            .get("k")
            .and_then(Value::as_u64)
            .ok_or("a sidecar entry has no kind")?;
        if kind > 4 {
            return Err("a sidecar entry has an unknown kind".into());
        }
        let slot = values.get_mut(arg).ok_or("a sidecar argument is missing")?;
        let Some((last, parent)) = path.split_last() else {
            *slot = (kind != 0).then_some(Value::Null);
            continue;
        };
        let root = slot.as_mut().ok_or("a sidecar path is malformed")?;
        let node = navigate(root, parent).ok_or("a sidecar path is malformed")?;
        match (node, last, kind) {
            (Value::Object(_), Seg::Key(_), 0) => {}
            (Value::Object(fields), Seg::Key(key), _) => {
                let value = fields.get_mut(key).ok_or("a sidecar path is malformed")?;
                *value = Value::Null;
            }
            (Value::Array(items), Seg::Index(i), _) => {
                let value = items.get_mut(*i).ok_or("a sidecar path is malformed")?;
                *value = Value::Null;
            }
            _ => return Err("a sidecar path is malformed".into()),
        }
    }
    Ok(values)
}

/// A step from a value to one of its properties or items.
#[derive(Clone)]
enum Seg {
    Key(String),
    Index(usize),
}

/// The argument position and the path inside it of a sidecar entry.
fn segments(at: &[Value]) -> Result<(usize, Vec<Seg>), String> {
    let (first, rest) = at.split_first().ok_or("a sidecar path is empty")?;
    let arg = first
        .as_u64()
        .ok_or("a sidecar path does not start with an argument")? as usize;
    let path = rest
        .iter()
        .map(|seg| match seg {
            Value::String(key) => Ok(Seg::Key(key.clone())),
            Value::Number(n) => n
                .as_u64()
                .map(|i| Seg::Index(i as usize))
                .ok_or_else(|| "a sidecar index is malformed".to_string()),
            _ => Err("a sidecar path segment is malformed".to_string()),
        })
        .collect::<Result<_, _>>()?;
    Ok((arg, path))
}

/// The value at `path` below `value`, if the path exists.
fn navigate<'a>(value: &'a mut Value, path: &[Seg]) -> Option<&'a mut Value> {
    let mut current = value;
    for seg in path {
        current = match (current, seg) {
            (Value::Object(fields), Seg::Key(key)) => fields.get_mut(key)?,
            (Value::Array(items), Seg::Index(i)) => items.get_mut(*i)?,
            _ => return None,
        };
    }
    Some(current)
}
