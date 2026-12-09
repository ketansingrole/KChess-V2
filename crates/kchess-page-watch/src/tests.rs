//! The page over a stand-in Lichess: opening it from other pages, its feed, channels, presence
//! and broadcasts, and what each shows when Lichess fails.

use super::{Tab, ViewPreference, WatchPage};
use kchess_ui_nav::page::{PageTab as _, PageView as _};

/// A stand-in Lichess: broadcasts answer (a search finds one tournament with one round); the
/// listing and everything else fail.
fn lichess() -> kchess_testkit::Server {
    kchess_testkit::Server::start(|request, out| match request.path() {
        "/api/broadcast/search" => kchess_testkit::json(
            out,
            200,
            &serde_json::json!({ "currentPageResults": [
                { "tour": { "id": "tourid01", "name": "Open" }, "round": null }
            ] }),
        ),
        "/api/broadcast/tourid01" => kchess_testkit::json(
            out,
            200,
            &serde_json::json!({
                "tour": { "id": "tourid01", "name": "Open" },
                "rounds": [{ "id": "roundid1", "name": "Round 1", "finished": true }],
                "defaultRoundId": "roundid1"
            }),
        ),
        _ => kchess_testkit::respond(out, 500, "text/plain", b""),
    })
    .expect("a stand-in Lichess")
}

