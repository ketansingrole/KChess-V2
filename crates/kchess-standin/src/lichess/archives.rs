//! The game archives the app downloads: Lichess's broadcast and rated games databases, TCEC's
//! release, and the Antichess tablebase.

use std::net::TcpStream;

use kchess_testkit::Request;
use serde_json::json;

use super::broadcasts::broadcast_public;
use super::social::social_public;
use super::teams::team_public;
use super::tournaments::tournament_public;
use super::watch::{tv, watching};
use super::{Handle, not_found, reply};

/// TV, the tablebase, the social, tournament, team, Watch and broadcast reads, and the games
/// archives.
pub(super) fn public_archives(
    stand: &super::Stand,
    request: &Request,
    session: Option<&Handle>,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    // Lichess TV is public: a Rapid game two moves in and an Atomic one at its start, each
    // channel's feed open until the app hangs up. Other channels and the channel list send
    // nothing, as a test of TV out of reach needs.
    // So are a puzzle race's results, every leaderboard's top ten and the tournaments' pages:
    // results, teams, games, a Swiss event and a player's arenas.
    // So are teams: finding them, and each one with its members and events, which say whether
    // the account asking is in it.
    if let Some(answer) = tv(stand, out, request)
        .or_else(|| variant_tablebase(out, request))
        .or_else(|| social_public(request, out))
        .or_else(|| tournament_public(request, out))
        .or_else(|| team_public(request, session, out))
    {
        return Some(answer);
    }
    // Watch's other public reads: a player's game and its chat, streamers, simuls, a channel's other
    // games, the followed players' games and boards side by side.
    if let Some(answer) = watching(stand, out, request) {
        return Some(answer);
    }
    // A broadcast's other public reads: the official list, a creator's, its players and team
    // standings, its games, and every live round at once.
    if let Some(answer) = broadcast_public(request, out) {
        return Some(answer);
    }
    // Broadcasts are public: a listing whose covers are KChess's icons, as Lichess names its
    // pictures (`image.lichess.org`, which the app reads here); and a tournament of two rounds,
    // which a round's link finds.
    // The broadcast games archive (`database.lichess.org/broadcast/`): one month of two games.
    if let Some(name) = request.path().strip_prefix("/database/broadcast/") {
        return Some(match master_archive(name) {
            Some(body) => kchess_testkit::respond(out, 200, "application/octet-stream", &body),
            None => not_found(out),
        });
    }
    // TCEC's latest release on GitHub, and its compact zip of engine games.
    if let Some(answer) = tcec_release(request.path()) {
        let (content_type, body) = answer;
        return Some(kchess_testkit::respond(out, 200, content_type, &body));
    }
    // Lichess's rated games (`database.lichess.org/standard/`): two months, each with one game
    // of two 2400s among weaker and faster ones.
    if let Some(name) = request.path().strip_prefix("/database/standard/") {
        return Some(match standard_archive(name) {
            Some(body) => kchess_testkit::respond(out, 200, "application/octet-stream", &body),
            None => not_found(out),
        });
    }
    None
}

/// The month the broadcast games archive lists, and its games.
pub const MASTER_MONTH: &str = "2026-10";
pub const MASTER_GAMES: &str = "[Event \"Grand Open\"]\n[Date \"2026.10.04\"]\n\
     [White \"Firouzja, Alireza\"]\n[Black \"Caruana, Fabiano\"]\n[Result \"1-0\"]\n\
     [WhiteElo \"2760\"]\n[BlackElo \"2790\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0\n\n\
     [Event \"Grand Open\"]\n[Date \"2026.10.05\"]\n[White \"Caruana, Fabiano\"]\n\
     [Black \"Firouzja, Alireza\"]\n[Result \"1/2-1/2\"]\n\n1. d4 d5 1/2-1/2\n";

/// A file of the broadcast games archive: its list of months, their digests, or a month's games
/// packed as the archive packs them.
fn master_archive(name: &str) -> Option<Vec<u8>> {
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

/// The engine games of TCEC's release: a standard competition game, and a Chess960 one that
/// only the zip's other files hold.
pub const TCEC_GAME: &str = "[Event \"TCEC Season 29 - Superfinal\"]\n[Date \"2026.05.30\"]\n\
     [White \"Stockfish dev\"]\n[Black \"LCZero 0.32\"]\n[Result \"1-0\"]\n\n\
     1. d4 {book} Nf6 2. c4 e6 1-0\n\n";
const TCEC_FRC: &str = "[Event \"TCEC FRC 7\"]\n[Date \"2026.03.01\"]\n[White \"Fischer\"]\n\
     [Black \"Random\"]\n[Result \"0-1\"]\n\n1. e4 e5 0-1\n\n";

/// TCEC's compact zip: every game, then the standard competitions' and Chess960's files.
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

/// What the stand-in for TCEC's GitHub releases answers at `path`: the latest release, with the
/// zip's digest, or the zip.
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

/// The months of Lichess's rated games the stand-in lists, newest first.
pub const STANDARD_MONTHS: [&str; 2] = ["2026-10", "2026-09"];

/// A month of Lichess's rated games: a blitz game of two 2400s (kept at 2400), a bullet game of
/// two 2500s and a rapid game of two 1900s (both left out).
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

/// A file of Lichess's archive of rated games: its list of months, their digests, or a month's
/// games packed as the archive packs them.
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

/// Lichess's Antichess tablebase: taking the last piece wins for the side left with none.
fn variant_tablebase(out: &mut TcpStream, request: &Request) -> Option<std::io::Result<()>> {
    (request.path() == "/tablebase/antichess").then(|| {
        reply(
            out,
            &json!({ "category": "loss", "dtz": -1,
                     "moves": [{ "uci": "a1h1", "category": "win", "dtz": 1 }] }),
        )
    })
}
