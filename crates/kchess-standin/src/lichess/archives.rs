use std::net::TcpStream;

use kchess_testkit::Request;
use serde_json::json;

use super::broadcasts::broadcast_public;
use super::social::social_public;
use super::teams::team_public;
use super::tournaments::tournament_public;
use super::watch::{tv, watching};
use super::{Handle, not_found, reply};

pub(super) fn public_archives(
    stand: &super::Stand,
    request: &Request,
    session: Option<&Handle>,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    if let Some(answer) = tv(stand, out, request)
        .or_else(|| antichess_tablebase(out, request))
        .or_else(|| social_public(request, out))
        .or_else(|| tournament_public(request, out))
        .or_else(|| team_public(request, session, out))
    {
        return Some(answer);
    }
    if let Some(answer) = watching(stand, out, request) {
        return Some(answer);
    }
    if let Some(answer) = broadcast_public(request, out) {
        return Some(answer);
    }
    if let Some(name) = request.path().strip_prefix("/database/broadcast/") {
        return Some(match broadcast_archive(name) {
            Some(body) => kchess_testkit::respond(out, 200, "application/octet-stream", &body),
            None => not_found(out),
        });
    }
    if let Some(answer) = tcec_release(request.path()) {
        let (content_type, body) = answer;
        return Some(kchess_testkit::respond(out, 200, content_type, &body));
    }
    if let Some(name) = request.path().strip_prefix("/database/standard/") {
        return Some(match standard_archive(name) {
            Some(body) => kchess_testkit::respond(out, 200, "application/octet-stream", &body),
            None => not_found(out),
        });
    }
    None
}

pub const MASTER_MONTH: &str = "2026-10";
pub const MASTER_GAMES: &str = "[Event \"Grand Open\"]\n[Date \"2026.10.04\"]\n\
     [White \"Firouzja, Alireza\"]\n[Black \"Caruana, Fabiano\"]\n[Result \"1-0\"]\n\
     [WhiteElo \"2760\"]\n[BlackElo \"2790\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0\n\n\
     [Event \"Grand Open\"]\n[Date \"2026.10.05\"]\n[White \"Caruana, Fabiano\"]\n\
     [Black \"Firouzja, Alireza\"]\n[Result \"1/2-1/2\"]\n\n1. d4 d5 1/2-1/2\n";

fn broadcast_archive(name: &str) -> Option<Vec<u8>> {
    use sha2::Digest as _;
    let file = format!("lichess_db_broadcast_{MASTER_MONTH}.pgn.zst");
    let month = || {
        ruzstd::encoding::compress_to_vec(
            MASTER_GAMES.as_bytes(),
            ruzstd::encoding::CompressionLevel::Fastest,
        )
    };
    if name == "list.txt" {
        Some(format!("https://database.lichess.org/broadcast/{file}\n").into_bytes())
    } else if name == "sha256sums.txt" {
        let digest = kchess_delta::hex(&sha2::Sha256::digest(month()));
        Some(format!("{digest}  {file}\n").into_bytes())
    } else if name == file {
        Some(month())
    } else {
        None
    }
}

pub const TCEC_GAME: &str = "[Event \"TCEC Season 29 - Superfinal\"]\n[Date \"2026.05.30\"]\n\
     [White \"Stockfish dev\"]\n[Black \"LCZero 0.32\"]\n[Result \"1-0\"]\n\n\
     1. d4 {book} Nf6 2. c4 e6 1-0\n\n";
const TCEC_FRC: &str = "[Event \"TCEC FRC 7\"]\n[Date \"2026.03.01\"]\n[White \"Fischer\"]\n\
     [Black \"Random\"]\n[Result \"0-1\"]\n\n1. e4 e5 0-1\n\n";

#[allow(clippy::expect_used, reason = "a zip written to memory")]
fn tcec_zip() -> Vec<u8> {
    use std::io::Write as _;
    use zip::write::SimpleFileOptions;
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    for (name, text) in [
        ("TCEC-everything.pgn", format!("{TCEC_GAME}{TCEC_FRC}")),
        (
            "TCEC-everything-compet-traditional.pgn",
            TCEC_GAME.to_string(),
        ),
        ("TCEC-everything-compet-frc.pgn", TCEC_FRC.to_string()),
    ] {
        writer.start_file(name, options).expect("starts a file");
        writer.write_all(text.as_bytes()).expect("writes it");
    }
    writer.finish().expect("finishes").into_inner()
}

fn tcec_release(path: &str) -> Option<(&'static str, Vec<u8>)> {
    use sha2::Digest as _;
    const TAG: &str = "S29-final";
    const ASSET: &str = "TCEC-everything-compact.zip";
    if path == "/tcec/latest" {
        let digest = kchess_delta::hex(&sha2::Sha256::digest(tcec_zip()));
        let answer = json!({
            "tag_name": TAG,
            "assets": [{ "name": ASSET, "digest": format!("sha256:{digest}") }],
        });
        return Some(("application/json", answer.to_string().into_bytes()));
    }
    (path == format!("/tcec/download/{TAG}/{ASSET}")).then(|| ("application/zip", tcec_zip()))
}

pub const STANDARD_MONTHS: [&str; 2] = ["2026-10", "2026-09"];

fn standard_games(month: &str) -> String {
    let date = month.replace('-', ".");
    let game = |white: &str, black: &str, elo: u32, control: &str, result: &str| {
        format!(
            "[Event \"Rated game\"]\n[Date \"{date}.03\"]\n[UTCDate \"{date}.03\"]\n[White \"{white}\"]\n\
             [Black \"{black}\"]\n[Result \"{result}\"]\n[WhiteElo \"{elo}\"]\n\
             [BlackElo \"{elo}\"]\n[TimeControl \"{control}\"]\n\n1. e4 e5 {result}\n\n"
        )
    };
    [
        game(&format!("Strong {month}"), "Rival", 2450, "180+2", "1-0"),
        game("Fast", "Faster", 2500, "60+0", "0-1"),
        game("Club", "Player", 1900, "600+0", "1/2-1/2"),
    ]
    .concat()
}

fn standard_archive(name: &str) -> Option<Vec<u8>> {
    use sha2::Digest as _;
    let file = |month: &str| format!("lichess_db_standard_rated_{month}.pgn.zst");
    let packed = |month: &str| {
        ruzstd::encoding::compress_to_vec(
            standard_games(month).as_bytes(),
            ruzstd::encoding::CompressionLevel::Fastest,
        )
    };
    if name == "list.txt" {
        let list: String = STANDARD_MONTHS
            .iter()
            .map(|month| format!("https://database.lichess.org/standard/{}\n", file(month)))
            .collect();
        return Some(list.into_bytes());
    }
    if name == "sha256sums.txt" {
        let sums: String = STANDARD_MONTHS
            .iter()
            .map(|month| {
                let digest = kchess_delta::hex(&sha2::Sha256::digest(packed(month)));
                format!("{digest}  {}\n", file(month))
            })
            .collect();
        return Some(sums.into_bytes());
    }
    STANDARD_MONTHS
        .iter()
        .find(|month| name == file(month))
        .map(|month| packed(month))
}

fn antichess_tablebase(out: &mut TcpStream, request: &Request) -> Option<std::io::Result<()>> {
    (request.path() == "/tablebase/antichess").then(|| {
        reply(
            out,
            &json!({ "category": "loss", "dtz": -1,
                     "moves": [{ "uci": "a1h1", "category": "win", "dtz": 1 }] }),
        )
    })
}
