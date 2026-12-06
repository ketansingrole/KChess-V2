//! Lichess's engine host and the engines registered on the account.

use std::net::TcpStream;
use std::sync::atomic::{AtomicUsize, Ordering};

use kchess_testkit::Request;
use serde_json::{Value, json};

use super::{Handle, ndjson_lines, not_found, reply};

/// How many analyses Lichess's engine host was asked for, as an engine registered there.
pub static ENGINE_ANALYSES: AtomicUsize = AtomicUsize::new(0);

/// Lichess's engine host, which takes no login: no work waits for an engine served from here,
/// and an engine registered on Lichess analyses any position as 1. e4 e5 at +0.35.
pub(super) fn engine_host(out: &mut TcpStream, request: &Request) -> Option<std::io::Result<()>> {
    let path = request
        .path()
        .strip_prefix("/engine/api/external-engine/")?;
    if (request.method.as_str(), path) == ("POST", "work") {
        return Some(kchess_testkit::respond(out, 204, "text/plain", b""));
    }
    path.strip_suffix("/analyse")?;
    ENGINE_ANALYSES.fetch_add(1, Ordering::SeqCst);
    let report = |depth: u32| {
        json!({
            "time": depth * 100, "depth": depth, "nodes": depth * 100_000,
            "pvs": [{ "depth": depth, "cp": 35, "moves": ["e2e4", "e7e5"] }],
        })
    };
    Some(ndjson_lines(out, &[report(12), report(26)]))
}

/// The engines registered on the account: listed, registered, renamed and deleted, each change
/// kept among its writes.
pub(super) fn external_engines(
    out: &mut TcpStream,
    request: &Request,
    session: &Handle,
) -> Option<std::io::Result<()>> {
    let path = request.path();
    let rest = path.strip_prefix("/api/external-engine")?;
    let id = rest.strip_prefix('/').unwrap_or_default().to_string();
    let mut session = session.lock();
    let answer = match (request.method.as_str(), id.is_empty()) {
        ("GET", true) => reply(out, &json!(session.engines)),
        ("POST", true) => {
            let sent: Value = serde_json::from_str(&request.body).unwrap_or_default();
            let engine = json!({
                "id": format!("eei_e2e{}", session.engines.len() + 1),
                "name": sent["name"], "maxThreads": sent["maxThreads"], "maxHash": sent["maxHash"],
                "variants": sent["variants"], "providerData": sent["providerData"],
                "clientSecret": "ees_e2e", "userId": session.username.to_lowercase(),
            });
            session.engines.push(engine.clone());
            session.writes.push(format!("POST {path}"));
            reply(out, &engine)
        }
        ("PUT", false) => {
            let sent: Value = serde_json::from_str(&request.body).unwrap_or_default();
            let Some(engine) = session.engines.iter_mut().find(|engine| engine["id"] == id) else {
                return Some(not_found(out));
            };
            engine["name"] = sent["name"].clone();
            let engine = engine.clone();
            session.writes.push(format!("PUT {path} {}", sent["name"]));
            reply(out, &engine)
        }
        ("DELETE", false) => {
            session.engines.retain(|engine| engine["id"] != id);
            session.writes.push(format!("DELETE {path}"));
            reply(out, &json!({ "ok": true }))
        }
        ("GET", false) => match session.engines.iter().find(|engine| engine["id"] == id) {
            Some(engine) => reply(out, engine),
            None => not_found(out),
        },
        _ => return None,
    };
    Some(answer)
}
