//! Studies: the public ones a link opens, and the signed-in account's own.

use std::io::Write;
use std::net::TcpStream;
use std::time::Duration;

use serde_json::json;

use super::{Handle, Session, ndjson_lines, pgn};

/// When the account's own studies last changed, as Lichess's `Last-Modified` writes it.
fn studies_modified(session: &Session) -> String {
    let seconds = session.studies_edited;
    format!(
        "Wed, 01 Jan 2020 {:02}:{:02}:{:02} GMT",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

/// The signed-in account's own studies: listed, exported whole or one at a time, asked when
/// each last changed (`HEAD`), and a chapter deleted. `None` for any other request.
pub(super) fn own_studies(
    session: &Handle,
    method: &str,
    path: &str,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    Some(match (method, path) {
        ("GET", "/api/study/by/Tester") => ndjson_lines(
            out,
            &[
                json!({ "id": OWN_STUDIES[0], "name": "Tester's openings", "updatedAt": 1_700_000_000_000_i64 }),
                json!({ "id": OWN_STUDIES[1], "name": "Tester's endgames", "updatedAt": 1_700_000_000_000_i64 }),
            ],
        ),
        ("GET", "/api/study/by/Tester/export.pgn") => {
            session.lock().writes.push(format!("GET {path}"));
            let both = format!("{}\n\n\n{}", own_study(0), own_study(1));
            pgn(out, &both)
        }
        ("GET", p)
            if OWN_STUDIES
                .iter()
                .any(|id| p == format!("/api/study/{id}.pgn")) =>
        {
            let modified = {
                let mut session = session.lock();
                session.writes.push(format!("GET {p}"));
                studies_modified(&session)
            };
            let index = usize::from(p.contains(OWN_STUDIES[1]));
            let body = own_study(index);
            let head = kchess_testkit::sized_head(
                200,
                &[
                    ("Content-Type", "application/x-chess-pgn"),
                    ("Last-Modified", &modified),
                ],
                body.len(),
            );
            out.write_all(head.as_bytes())
                .and_then(|()| out.write_all(body.as_bytes()))
                .and_then(|()| kchess_testkit::answered(out))
        }
        // When the study last changed: 2020, unless a test moves it on.
        ("HEAD", p)
            if OWN_STUDIES
                .iter()
                .any(|id| p == format!("/api/study/{id}.pgn")) =>
        {
            let modified = {
                let mut session = session.lock();
                session.writes.push(format!("HEAD {p}"));
                studies_modified(&session)
            };
            let head = kchess_testkit::sized_head(200, &[("Last-Modified", &modified)], 0);
            out.write_all(head.as_bytes())
                .and_then(|()| kchess_testkit::answered(out))
        }
        ("DELETE", p) if p.starts_with("/api/study/") => {
            session.lock().writes.push(format!("DELETE {p}"));
            while session.lock().hold_study_deletes {
                std::thread::sleep(Duration::from_millis(5));
            }
            kchess_testkit::respond(out, 204, "text/plain", b"")
        }
        _ => return None,
    })
}

/// A public study, the chapter its link names, and one in a variant the board cannot play.
pub const STUDY: &str = "kcStudy1";
pub const STUDY_CHAPTER: &str = "kcChap01";
pub const VARIANT_STUDY: &str = "kcStudy2";
/// The signed-in account's own studies, two chapters each.
pub const OWN_STUDIES: [&str; 2] = ["kcOwnSt1", "kcOwnSt2"];

/// The account's own study `index`, as Lichess exports it: each chapter names its study.
fn own_study(index: usize) -> String {
    let (id, name) = [
        (OWN_STUDIES[0], "Tester's openings"),
        (OWN_STUDIES[1], "Tester's endgames"),
    ][index];
    (1..=2)
        .map(|chapter| {
            format!(
                "[Event \"{name}: Chapter {chapter}\"]\n[StudyName \"{name}\"]\n\
                 [ChapterName \"Chapter {chapter}\"]\n\
                 [Site \"https://lichess.org/study/{id}/kcChap0{chapter}\"]\n\n1. e4 *"
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n\n")
}
pub(super) const STUDY_PGN: &str = "[Event \"KChess study: Queen's Gambit\"]\n[ChapterName \"Queen's Gambit\"]\n\
[Orientation \"black\"]\n\n1. d4 d5 2. c4 e6 { Declined } *\n\n\n\
[Event \"KChess study: Second\"]\n\n1. e4 *\n\n\n";
