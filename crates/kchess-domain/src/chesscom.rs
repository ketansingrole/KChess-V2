//! Chess.com games as KChess keeps synced games: a game from a player's monthly archive
//! (`api.chess.com/pub/player/{name}/games/{yyyy}/{mm}`) becomes the row a Lichess game becomes,
//! with Lichess's words for its speed, variant and how it ended, so History, the review queue,
//! insights and mistake drills read both alike.
//!
//! A Chess.com player's games are kept under the account `name@chess.com` (a Lichess name has no
//! `@`), and each game's id is `cc-l<number>` (live) or `cc-d<number>` (daily): a Lichess id has
//! no dash, so ids from the two sites never meet.

use serde_json::{Value, json};

use crate::perf::Speed;
use crate::pgn::{Game, parse_pgn};
use crate::review::san_to_uci;
use crate::rules;
use crate::training::openings::opening_at;

/// The suffix of a Chess.com player's account.
pub const ACCOUNT_SUFFIX: &str = "@chess.com";

/// `^[a-zA-Z0-9_-]{3,25}$`: what Chess.com accepts as a name.
pub(crate) fn is_username(name: &str) -> bool {
    (3..=25).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The account a Chess.com player's games are kept under.
pub fn account_of(username: &str) -> String {
    format!("{username}{ACCOUNT_SUFFIX}")
}

/// The Chess.com name of an account, when it is a Chess.com one.
pub fn username_of(account: &str) -> Option<&str> {
    let name = account.get(..account.len().checked_sub(ACCOUNT_SUFFIX.len())?)?;
    let suffix = account.get(name.len()..)?;
    (suffix.eq_ignore_ascii_case(ACCOUNT_SUFFIX) && is_username(name)).then_some(name)
}

/// `^cc-[ld][0-9]{1,20}$`: a Chess.com game's id as KChess keeps it.
pub fn is_game_id(id: &str) -> bool {
    id.strip_prefix("cc-l")
        .or_else(|| id.strip_prefix("cc-d"))
        .is_some_and(|number| {
            (1..=20).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit())
        })
}

/// The game a pasted chess.com link names, as KChess keeps its id: `chess.com/game/live/123`
/// and `chess.com/game/daily/123`, the older `chess.com/live/game/123` and
/// `chess.com/daily/game/123`, and each under `chess.com/analysis/`; with or without the scheme,
/// `www.` or `m.`, a query or an anchor. `None` for anything else, a Lichess link included.
pub(crate) fn pasted_game_link(text: &str) -> Option<String> {
    let text = text.trim();
    let rest = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
        .unwrap_or(text);
    let rest = rest
        .strip_prefix("www.")
        .or_else(|| rest.strip_prefix("m."))
        .unwrap_or(rest);
    let path = rest.strip_prefix("chess.com/")?;
    let path = path.split(['?', '#']).next()?.trim_end_matches('/');
    let path = path.strip_prefix("analysis/").unwrap_or(path);
    let parts: Vec<&str> = path.split('/').collect();
    let (kind, number) = match parts.as_slice() {
        ["game", kind @ ("live" | "daily"), number]
        | [kind @ ("live" | "daily"), "game", number] => (*kind, *number),
        _ => return None,
    };
    game_id(&format!("{kind}/{number}"))
}

/// A game's id from its link: `https://www.chess.com/game/live/123` is `cc-l123`.
pub fn game_id(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next()?.trim_end_matches('/');
    let mut parts = path.rsplit('/');
    let number = parts.next()?;
    let kind = match parts.next()? {
        "live" => 'l',
        "daily" => 'd',
        _ => return None,
    };
    let id = format!("cc-{kind}{number}");
    is_game_id(&id).then_some(id)
}

/// Lichess's speed for a Chess.com game, by its time control (`crate::time_control::speed_of`:
/// `1/86400`, a day a move, is correspondence). Chess.com's own class has the last word on a
/// daily game, and names the speed of a control KChess cannot read; failing both, classical.
pub(crate) fn speed(time_control: &str, time_class: &str) -> &'static str {
    if time_class == "daily" {
        return Speed::Correspondence.as_str();
    }
    crate::time_control::speed_of(time_control)
        .or_else(|| Speed::from_key(time_class))
        .unwrap_or(Speed::Classical)
        .as_str()
}

/// Lichess's variant key for Chess.com's rules; standard chess is `standard`. None for rules KChess
/// cannot replay (bughouse, odds and the rest), whose games are not kept.
pub(crate) fn variant(rules: &str) -> Option<&'static str> {
    Some(match rules {
        "chess" => "standard",
        "chess960" => "chess960",
        "kingofthehill" => "kingOfTheHill",
        "threecheck" => "threeCheck",
        "crazyhouse" => "crazyhouse",
        _ => return None,
    })
}

/// Lichess's status for how a game ended, from the loser's result (or either side's, in a draw).
pub(crate) fn status(loser_result: &str) -> &'static str {
    match loser_result {
        "checkmated" => "mate",
        "resigned" => "resign",
        "timeout" => "outoftime",
        "abandoned" => "timeout",
        "stalemate" => "stalemate",
        "kingofthehill" | "threecheck" => "variantEnd",
        _ => "draw",
    }
}

/// The game's start, from its PGN's `UTCDate` and `UTCTime`, in milliseconds.
fn started_at(game: &Game) -> Option<i64> {
    let date = game.header("UTCDate")?;
    let mut day = date.split('.').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (day.next()??, day.next()??, day.next()??);
    // Bounded years (±9999): an archive's `[UTCDate "300000000.01.01"]` overflowed the
    // arithmetic below, a panic in release builds that failed the month's sync every time.
    let days = crate::calendar::days_from_civil(year, month, day)?;
    let mut time = game
        .header("UTCTime")
        .unwrap_or("00:00:00")
        .split(':')
        .map(|part| part.parse::<i64>().ok());
    let (hours, minutes, seconds) = (
        time.next().flatten().unwrap_or(0),
        time.next().flatten().unwrap_or(0),
        time.next().flatten().unwrap_or(0),
    );
    if !(0..24).contains(&hours) || !(0..60).contains(&minutes) || !(0..=60).contains(&seconds) {
        return None;
    }
    Some(((days * 24 + hours) * 60 + minutes) * 60_000 + seconds * 1000)
}

/// The opening a standard game reaches, named from the bundled list as Lichess names it.
fn opening(start: &str, sans: &[String]) -> Option<String> {
    let fen = rules::parse_fen(start).map(|setup| rules::make_setup_fen(&setup))?;
    let uci = san_to_uci(&fen, sans);
    opening_at("standard", &fen, &uci, uci.len() as f64).map(|named| named.name)
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// One game of `username`'s archive as a synced game row (the `games` table's columns), or None
/// when it cannot be kept: rules KChess cannot replay, a game without its player, or no PGN.
pub fn game_row(username: &str, game: &Value) -> Option<Value> {
    let id = game_id(text(game, "url"))?;
    let variant = variant(text(game, "rules"))?;
    let pgn = text(game, "pgn");
    let parsed = parse_pgn(pgn).into_iter().next()?;
    let (white, black) = (game.get("white")?, game.get("black")?);
    let is = |side: &Value| text(side, "username").eq_ignore_ascii_case(username);
    let (color, player, opponent) = if is(white) {
        ("white", white, black)
    } else if is(black) {
        ("black", black, white)
    } else {
        return None;
    };
    let (white_result, black_result) = (text(white, "result"), text(black, "result"));
    let (winner, status) = if white_result == "win" {
        (Some("white"), status(black_result))
    } else if black_result == "win" {
        (Some("black"), status(white_result))
    } else {
        (None, status(white_result))
    };
    let speed = speed(text(game, "time_control"), text(game, "time_class"));
    let perf = if variant == "standard" {
        speed
    } else {
        variant
    };
    let sans = parsed.main_line_sans();
    let start = crate::position::setup_fen(&parsed).unwrap_or(crate::rules::INITIAL_FEN);
    let opening = (variant == "standard")
        .then(|| opening(start, &sans))
        .flatten();
    let ended_at = game
        .get("end_time")
        .and_then(Value::as_i64)
        .and_then(|s| s.checked_mul(1000));
    let started = started_at(&parsed).or(ended_at).unwrap_or(0);
    let rating = |side: &Value| side.get("rating").and_then(Value::as_i64);
    Some(json!({
        "account": account_of(username),
        "id": id,
        "createdAt": started,
        "lastMoveAt": ended_at.unwrap_or(started),
        "rated": game.get("rated").and_then(Value::as_bool).unwrap_or(false),
        "speed": speed,
        "perf": perf,
        "status": status,
        "winner": winner,
        "color": color,
        "opponent": text(opponent, "username"),
        "opponentRating": rating(opponent),
        "playerRating": rating(player),
        "ratingDiff": Value::Null,
        "opening": opening,
        "moves": sans.join(" "),
        "pgn": pgn,
    }))
}

/// A month of the archive list (`.../games/2024/03`), as `2024/03`.
pub fn archive_month(url: &str) -> Option<String> {
    let mut parts = url.trim_end_matches('/').rsplit('/');
    let month = parts.next()?;
    let year = parts.next()?;
    let valid = year.len() == 4
        && month.len() == 2
        && year
            .bytes()
            .chain(month.bytes())
            .all(|b| b.is_ascii_digit());
    valid.then(|| format!("{year}/{month}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PGN: &str = r#"[Event "Live Chess"]
[Site "Chess.com"]
[Date "2024.03.05"]
[White "Alice"]
[Black "bob"]
[Result "1-0"]
[UTCDate "2024.03.05"]
[UTCTime "10:20:30"]
[TimeControl "180+2"]

1. e4 {[%clk 0:03:01]} 1... c5 {[%clk 0:03:00]} 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 a6 6. Qh5 1-0"#;

    fn game(rules: &str, white: &str, black: &str, pgn: &str) -> Value {
        json!({
            "url": "https://www.chess.com/game/live/104785391234",
            "pgn": pgn,
            "time_control": "180+2",
            "time_class": "blitz",
            "end_time": 1_709_634_000,
            "rated": true,
            "rules": rules,
            "white": { "username": "Alice", "rating": 1500, "result": white },
            "black": { "username": "bob", "rating": 1450, "result": black },
        })
    }

    #[test]
    fn a_won_game_is_kept_as_lichess_would_keep_it() {
        let row = game_row("alice", &game("chess", "win", "resigned", PGN)).unwrap();
        assert_eq!(row["account"], "alice@chess.com");
        assert_eq!(row["id"], "cc-l104785391234");
        assert_eq!(row["color"], "white");
        assert_eq!(row["opponent"], "bob");
        assert_eq!(row["winner"], "white");
        assert_eq!(row["status"], "resign");
        assert_eq!(row["speed"], "blitz");
        assert_eq!(row["perf"], "blitz");
        assert_eq!(row["playerRating"], 1500);
        assert_eq!(row["opponentRating"], 1450);
        assert_eq!(row["moves"], "e4 c5 Nf3 d6 d4 cxd4 Nxd4 Nf6 Nc3 a6 Qh5");
        assert_eq!(row["createdAt"], 1_709_634_030_000_i64);
        assert_eq!(row["lastMoveAt"], 1_709_634_000_000_i64);
        assert!(
            row["opening"]
                .as_str()
                .unwrap()
                .starts_with("Sicilian Defense"),
            "{}",
            row["opening"]
        );
        // An empty `[FEN ""]` is the usual start: the game keeps its opening.
        let empty = PGN.replace("[TimeControl", "[FEN \"\"]\n[TimeControl");
        let row = game_row("alice", &game("chess", "win", "resigned", &empty)).unwrap();
        assert!(
            row["opening"]
                .as_str()
                .is_some_and(|name| name.starts_with("Sicilian Defense")),
            "{}",
            row["opening"]
        );
    }

    /// Each of these headers overflowed the date arithmetic: a panic in a release build (overflow
    /// checks are on), so one such game failed its whole month's sync on every try.
    #[test]
    fn an_impossible_date_or_time_falls_back_instead_of_overflowing() {
        let end_time = 1_709_634_000_i64;
        for (date, time) in [
            ("300000000.01.01", "00:00:00"),
            ("9223372036854775807.01.01", "00:00:00"),
            ("-9223372036854775808.01.01", "00:00:00"),
            ("2024.03.05", "9223372036854775807:0:0"),
            ("2024.03.05", "0:9223372036854775807:0"),
            ("2024.03.05", "-1:00:00"),
        ] {
            let pgn = PGN
                .replace("[UTCDate \"2024.03.05\"]", &format!("[UTCDate \"{date}\"]"))
                .replace("[UTCTime \"10:20:30\"]", &format!("[UTCTime \"{time}\"]"));
            assert!(
                pgn.contains(date) && pgn.contains(time),
                "the fixture has both headers"
            );
            let row = game_row("alice", &game("chess", "win", "checkmated", &pgn)).expect("row");
            assert_eq!(row["createdAt"], json!(end_time * 1000), "{date} {time}");
        }
        let mut huge = game("chess", "win", "checkmated", PGN);
        huge["end_time"] = json!(i64::MAX);
        assert!(game_row("alice", &huge).is_some());
    }

    #[test]
    fn every_result_has_lichess_words() {
        for (result, expected) in [
            ("checkmated", "mate"),
            ("resigned", "resign"),
            ("timeout", "outoftime"),
            ("abandoned", "timeout"),
            ("stalemate", "stalemate"),
            ("kingofthehill", "variantEnd"),
            ("threecheck", "variantEnd"),
            ("agreed", "draw"),
            ("repetition", "draw"),
            ("50move", "draw"),
            ("insufficient", "draw"),
            ("timevsinsufficient", "draw"),
        ] {
            assert_eq!(status(result), expected, "{result}");
        }
        let drawn = game_row("alice", &game("chess", "agreed", "agreed", PGN)).unwrap();
        assert_eq!(drawn["winner"], Value::Null);
        assert_eq!(drawn["status"], "draw");
        let stalemate = game_row("alice", &game("chess", "stalemate", "stalemate", PGN)).unwrap();
        assert_eq!(stalemate["status"], "stalemate");
    }

    #[test]
    fn variants_keep_their_rules_and_the_rest_are_skipped() {
        let pgn960 = r#"[Event "Live Chess - Chess960"]
[SetUp "1"]
[FEN "bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR w HFhf - 0 1"]
[Result "*"]

1. d4 d5 *"#;
        let row = game_row("alice", &game("chess960", "win", "resigned", pgn960)).unwrap();
        assert_eq!(row["perf"], "chess960");
        assert_eq!(row["speed"], "blitz");
        assert_eq!(row["opening"], Value::Null);
        assert!(row["pgn"].as_str().unwrap().contains("[FEN \"bbqnnrkr"));
        for (rules, perf) in [
            ("kingofthehill", "kingOfTheHill"),
            ("threecheck", "threeCheck"),
            ("crazyhouse", "crazyhouse"),
        ] {
            let row = game_row("alice", &game(rules, "win", rules, PGN)).unwrap();
            assert_eq!(row["perf"], perf);
        }
        assert!(game_row("alice", &game("bughouse", "win", "resigned", PGN)).is_none());
        assert!(game_row("alice", &game("oddschess", "win", "resigned", PGN)).is_none());
    }

    #[test]
    fn speeds_follow_lichess_estimate() {
        assert_eq!(speed("15", "bullet"), "ultraBullet");
        assert_eq!(speed("60", "bullet"), "bullet");
        assert_eq!(speed("120+1", "bullet"), "bullet");
        assert_eq!(speed("180", "blitz"), "blitz");
        assert_eq!(speed("300+5", "blitz"), "rapid");
        assert_eq!(speed("600", "rapid"), "rapid");
        assert_eq!(speed("1500", "rapid"), "classical");
        assert_eq!(speed("1800+30", "rapid"), "classical");
        assert_eq!(speed("1/86400", "daily"), "correspondence");
        // Either sign of a daily game is enough.
        assert_eq!(speed("1/86400", ""), "correspondence");
        assert_eq!(speed("600", "daily"), "correspondence");
        // Each bound starts the next speed, as on Lichess.
        assert_eq!(speed("29", "bullet"), "ultraBullet");
        assert_eq!(speed("30", "bullet"), "bullet");
        assert_eq!(speed("179", "bullet"), "bullet");
        assert_eq!(speed("180", "blitz"), "blitz");
        assert_eq!(speed("479", "blitz"), "blitz");
        assert_eq!(speed("480", "blitz"), "rapid");
        assert_eq!(speed("1499", "rapid"), "rapid");
    }

    /// A control KChess cannot read was zero seconds, so every such game was UltraBullet.
    #[test]
    fn an_unreadable_control_takes_chess_com_s_class() {
        assert_eq!(speed("", "blitz"), "blitz");
        assert_eq!(speed("abc", "rapid"), "rapid");
        assert_eq!(speed("60+0.5", "bullet"), "bullet");
        assert_eq!(speed("?", ""), "classical");
    }

    #[test]
    fn a_daily_game_is_correspondence_with_its_own_ids() {
        let mut daily = game("chess", "win", "resigned", PGN);
        daily["url"] = json!("https://www.chess.com/game/daily/987654");
        daily["time_control"] = json!("1/259200");
        daily["time_class"] = json!("daily");
        let row = game_row("alice", &daily).unwrap();
        assert_eq!(row["id"], "cc-d987654");
        assert_eq!(row["speed"], "correspondence");
        assert_eq!(row["perf"], "correspondence");
    }

    /// Each form of a pasted Chess.com game link reads as the id its synced game is kept under.
    #[test]
    fn pasted_game_links_name_their_game() {
        for (link, id) in [
            (
                "https://www.chess.com/game/live/104785391234",
                "cc-l104785391234",
            ),
            ("https://www.chess.com/game/daily/987654", "cc-d987654"),
            ("chess.com/game/live/42/", "cc-l42"),
            ("http://chess.com/live/game/42", "cc-l42"),
            ("https://www.chess.com/daily/game/987654", "cc-d987654"),
            (
                "https://m.chess.com/game/live/42?username=someone",
                "cc-l42",
            ),
            ("https://www.chess.com/game/live/42#3", "cc-l42"),
            (
                "https://www.chess.com/analysis/game/live/42?tab=review",
                "cc-l42",
            ),
            ("https://www.chess.com/analysis/game/daily/42", "cc-d42"),
            ("  https://www.chess.com/game/live/42\n", "cc-l42"),
        ] {
            assert_eq!(pasted_game_link(link).as_deref(), Some(id), "{link}");
        }
        for link in [
            "https://www.chess.com/game/computer/42",
            "https://www.chess.com/game/live/abc",
            "https://www.chess.com/game/live",
            "https://www.chess.com/member/hikaru",
            "https://www.chess.com/game/live/42/extra",
            "https://api.chess.com/pub/game/live/42",
            "https://notchess.com/game/live/42",
            "https://lichess.org/game/live/42",
            "https://lichess.org/abcdEFGH",
        ] {
            assert_eq!(pasted_game_link(link), None, "{link}");
        }
    }

    #[test]
    fn ids_accounts_and_months_are_strict() {
        assert!(is_game_id("cc-l1"));
        assert!(is_game_id("cc-d12345678901234567890"));
        assert!(!is_game_id("cc-x1"));
        assert!(!is_game_id("cc-l"));
        assert!(!is_game_id("cc-l12a"));
        assert!(!is_game_id("abcd1234"));
        assert_eq!(
            game_id("https://www.chess.com/game/live/42/"),
            Some("cc-l42".into())
        );
        assert_eq!(
            game_id("https://www.chess.com/analysis/game/live/42"),
            Some("cc-l42".into())
        );
        assert_eq!(game_id("https://www.chess.com/game/computer/42"), None);
        assert_eq!(username_of("Hikaru@chess.com"), Some("Hikaru"));
        assert_eq!(username_of("Hikaru@Chess.com"), Some("Hikaru"));
        assert_eq!(username_of("Hikaru"), None);
        assert_eq!(username_of("ab@chess.com"), None);
        assert_eq!(username_of("a b@chess.com"), None);
        assert!(is_username("magnus_carlsen-1"));
        assert!(!is_username("ab"));
        assert_eq!(
            archive_month("https://api.chess.com/pub/player/a/games/2024/03"),
            Some("2024/03".into())
        );
        assert_eq!(
            archive_month("https://api.chess.com/pub/player/a/games"),
            None
        );
        for url in [
            "https://api.chess.com/pub/player/a/games/24/03",
            "https://api.chess.com/pub/player/a/games/2024/3",
            "https://api.chess.com/pub/player/a/games/2024/0x",
        ] {
            assert_eq!(archive_month(url), None, "{url}");
        }
    }
}
