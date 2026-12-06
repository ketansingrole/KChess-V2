//! Broadcasts: the listing and its covers, a tournament, its rounds, players and boards, and the
//! organiser's writes.

use std::net::TcpStream;

use kchess_testkit::Request;
use serde_json::{Value, json};

use super::watch::sent;
use super::{Handle, ndjson_lines, not_found, now_ms, pgn, reply};

/// The broadcasts' fixed pages: the listing, its covers, a tournament, its rounds and boards.
pub(super) fn public_broadcasts(
    request: &Request,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    match (request.method.as_str(), request.path()) {
        ("GET", "/api/broadcast/top") => return Some(reply(out, &broadcast_listing())),
        ("GET", "/display") => {
            let cover: &[u8] = match request.query("path").as_deref() {
                Some("light.png") => include_bytes!("../../../../apps/gpui/build/icon-light.png"),
                Some("dark.png") => include_bytes!("../../../../apps/gpui/build/icon-dark.png"),
                _ => return Some(not_found(out)),
            };
            return Some(kchess_testkit::respond(out, 200, "image/png", cover));
        }
        ("GET", path) if path == format!("/api/broadcast/{BROADCAST_TOUR}") => {
            return Some(reply(
                out,
                &json!({
                    "tour": { "id": BROADCAST_TOUR, "name": "KChess Open", "teamTable": true },
                    "rounds": [
                        { "id": BROADCAST_ROUNDS[0], "name": "Round 1", "finished": true },
                        { "id": BROADCAST_ROUNDS[1], "name": "Round 2", "ongoing": true },
                    ],
                    "defaultRoundId": BROADCAST_ROUNDS[1],
                }),
            ));
        }
        ("GET", path)
            if BROADCAST_ROUNDS
                .iter()
                .any(|round| path == format!("/api/broadcast/-/-/{round}")) =>
        {
            let round = path.rsplit('/').next().unwrap_or_default();
            return Some(reply(
                out,
                &json!({ "tour": { "id": BROADCAST_TOUR }, "round": { "id": round } }),
            ));
        }
        // The finished first round has one board; the live one has none yet.
        ("GET", path) if path.starts_with("/api/stream/broadcast/round/") => {
            if path.contains(BROADCAST_ROUNDS[0]) {
                return Some(pgn(out, BROADCAST_BOARD));
            }
            return Some(pgn(out, ""));
        }
        _ => {}
    }
    None
}

/// Lichess's featured broadcasts (`/api/broadcast/top`): two live, two coming up, four finished.
fn broadcast_listing() -> Value {
    let now = now_ms() as i64;
    let hour = 3_600_000;
    let entry = |tour: &str, name: &str, cover: Option<&str>, round: Value| {
        let image = cover.map(|cover| {
            format!(
                "https://image.lichess.org/display?fmt=png&h=400&op=thumbnail&path={cover}&w=800"
            )
        });
        json!({
            "tour": {
                "id": tour,
                "name": name,
                "image": image,
                "info": { "players": "Carlsen, Nakamura, Firouzja, Caruana" },
            },
            "round": round,
        })
    };
    let round = |id: &str, name: &str, state: Value| {
        let mut round = json!({ "id": id, "name": name });
        if let (Some(round), Some(state)) = (round.as_object_mut(), state.as_object()) {
            round.extend(state.clone());
        }
        round
    };
    let past: Vec<Value> = [
        "Spring Blitz",
        "City Championship",
        "Women's Open",
        "Club Rapid",
    ]
    .iter()
    .enumerate()
    .map(|(index, name)| {
        entry(
            &format!("kcPast{index:02}"),
            name,
            (index % 2 == 0).then_some(if index % 4 == 0 {
                "dark.png"
            } else {
                "light.png"
            }),
            round(
                &format!("kcPastR{index}"),
                "Round 9",
                json!({ "finished": true, "finishedAt": now - (index as i64 + 1) * 24 * hour }),
            ),
        )
    })
    .collect();
    json!({
        "active": [
            entry(BROADCAST_TOUR, "KChess Open", Some("light.png"),
                round(BROADCAST_ROUNDS[1], "Round 2", json!({ "ongoing": true, "startsAt": now - hour }))),
            entry("kcTour02", "Lakeside Rapid", Some("dark.png"),
                round("kcRound3", "Round 5", json!({ "ongoing": true, "startsAt": now - 2 * hour }))),
        ],
        "upcoming": [
            entry("kcTour03", "Autumn Classic", Some("dark.png"),
                round("kcRound4", "Round 1", json!({ "startsAt": now + 3 * hour }))),
            entry("kcTour04", "Junior Masters", None,
                round("kcRound5", "Round 1", json!({ "startsAt": now + 26 * hour }))),
        ],
        "past": { "currentPageResults": past },
    })
}

/// The broadcast a pasted lichess.org/broadcast link opens, and its two rounds.
pub const BROADCAST_TOUR: &str = "kcTour01";
pub const BROADCAST_ROUNDS: [&str; 2] = ["kcRound1", "kcRound2"];
/// The first round's one board.
pub const BROADCAST_BOARD: &str = "[Event \"KChess Open\"]\n[White \"Ada\"]\n[Black \"Bo\"]\n\
[Result \"*\"]\n[ChapterURL \"https://lichess.org/broadcast/kchess-open/round-1/kcRound1/kcBoard1\"]\n\n\
1. e4 e5 2. Nf3 *\n\n\n";

/// The broadcast the official list names.
pub const OFFICIAL_TOUR: &str = "kcOfTour";
/// The creator whose broadcasts a search ("@name") lists, a page at a time.
pub const BROADCAST_CREATOR: &str = "kcCreator";
/// The player of `BROADCAST_TOUR` found by their FIDE id.
pub const BROADCAST_PLAYER: &str = "1503014";

/// The public broadcast routes `serve` answers, each recorded (`watch_sent`), or None for
/// another path.
pub(super) fn broadcast_public(
    request: &Request,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    let path = request.path();
    let tour = format!("/broadcast/{BROADCAST_TOUR}");
    let answer = match (request.method.as_str(), path) {
        ("GET", "/api/broadcast") => ndjson_lines(
            out,
            &[json!({
                "tour": { "id": OFFICIAL_TOUR, "name": "KChess Official" },
                "rounds": [{ "id": "kcOffR01", "name": "Round 1", "ongoing": true }],
            })],
        ),
        ("GET", p) if p.starts_with("/api/broadcast/by/") => {
            let page: u32 = request
                .query("page")
                .and_then(|page| page.parse().ok())
                .unwrap_or(1);
            let name = p.trim_start_matches("/api/broadcast/by/");
            reply(
                out,
                &json!({
                    "currentPage": page,
                    "nbPages": 2,
                    "currentPageResults": [
                        { "tour": { "id": format!("kcByPg0{page}"), "name": format!("{name}'s Open {page}") } },
                    ],
                }),
            )
        }
        ("GET", p) if p == format!("{tour}/players") => reply(
            out,
            &json!([
                { "name": "Ada", "fideId": 1503014, "fed": "NOR", "rating": 2800, "title": "GM",
                  "score": 1.5, "played": 2, "rank": 1 },
                { "name": "Bo", "fed": "SWE", "rating": 2650, "score": 0.5, "played": 2, "rank": 2 },
            ]),
        ),
        ("GET", p) if p == format!("{tour}/players/{BROADCAST_PLAYER}") => reply(
            out,
            &json!({
                "name": "Ada", "fideId": 1503014, "title": "GM", "rating": 2800, "score": 1.5,
                "played": 2,
                "games": [
                    { "round": BROADCAST_ROUNDS[0], "id": "kcBoard1",
                      "opponent": { "name": "Bo", "rating": 2650 }, "color": "white",
                      "points": "1" },
                ],
            }),
        ),
        ("GET", p) if p == format!("{tour}/teams/standings") => reply(
            out,
            &json!([
                { "name": "KChess Club", "mp": 4, "gp": 6.5, "averageRating": 2400,
                  "matches": [{}, {}] },
            ]),
        ),
        ("GET", p)
            if p == format!("/api/broadcast/{BROADCAST_TOUR}.pgn")
                || BROADCAST_ROUNDS
                    .iter()
                    .any(|round| p == format!("/api/broadcast/round/{round}.pgn")) =>
        {
            pgn(out, BROADCAST_BOARD)
        }
        // Every live round at once: each game names its round, as Lichess's feed does.
        ("GET", p) if p.starts_with("/api/stream/broadcast/tour/") => pgn(
            out,
            &BROADCAST_BOARD.replacen(
                "[Result",
                &format!(
                    "[BroadcastURL \"https://lichess.org/broadcast/kchess-open/round-2/{}\"]\n[Result",
                    BROADCAST_ROUNDS[1]
                ),
                1,
            ),
        ),
        _ => return None,
    };
    sent(request);
    Some(answer)
}

/// The organiser's broadcast routes, as the signed-in account: its rounds (`BROADCAST_TOUR`'s
/// live one), and its writes, recorded with what they send.
pub(super) fn broadcast_write(
    session: &Handle,
    request: &Request,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    let path = request.path();
    let round = |id: &str| {
        json!({
            "round": { "id": id, "name": "Round 2", "ongoing": true },
            "tour": { "id": BROADCAST_TOUR, "name": "KChess Open" },
            "study": { "writeable": true },
        })
    };
    if request.method == "GET" && path == "/api/broadcast/my-rounds" {
        session.lock().writes.push(format!("GET {path}"));
        return Some(ndjson_lines(out, &[round(BROADCAST_ROUNDS[1])]));
    }
    let organised = path == "/broadcast/new"
        || path.starts_with(&format!("/broadcast/{BROADCAST_TOUR}/"))
        || path.starts_with("/broadcast/round/")
        || path.starts_with("/api/broadcast/round/");
    if request.method != "POST" || !organised {
        return None;
    }
    session
        .lock()
        .writes
        .push(format!("POST {path} {}", request.body.trim()));
    Some(if path == "/broadcast/new" {
        reply(
            out,
            &json!({ "tour": { "id": BROADCAST_TOUR, "name": "KChess Open" }, "rounds": [] }),
        )
    } else if path.ends_with("/edit") && !path.contains("/round/") || path.ends_with("/reset") {
        reply(out, &json!({ "ok": true }))
    } else if path.ends_with("/push") {
        reply(
            out,
            &json!({ "games": [{ "tags": { "White": "White" }, "moves": 3 }] }),
        )
    } else {
        reply(out, &round(BROADCAST_ROUNDS[1]))
    })
}
