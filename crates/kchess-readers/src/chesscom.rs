use serde::Deserialize;
use serde_json::Value;

use kchess_contracts::types::LichessGame;
use kchess_domain::chesscom::{account_of, game_id};
use kchess_domain::color::Color;
use kchess_domain::perf::{Perf, Speed};
use kchess_domain::pgn::{Game, parse_pgn};
use kchess_domain::records::games::GameStatus;
use kchess_domain::review::san_to_uci;
use kchess_domain::rules;
use kchess_domain::training::openings::opening_at;
use kchess_domain::variant::Variant;

#[derive(Deserialize)]
struct ArchiveGame {
    #[serde(default)]
    url: String,
    #[serde(default)]
    pgn: String,
    #[serde(default)]
    time_control: String,
    #[serde(default)]
    time_class: String,
    #[serde(default)]
    end_time: Option<i64>,
    #[serde(default)]
    rated: bool,
    #[serde(default)]
    rules: Rules,
    white: Side,
    black: Side,
}

#[derive(Deserialize)]
struct Side {
    #[serde(default)]
    username: String,
    #[serde(default)]
    rating: Option<i64>,
    #[serde(default)]
    result: SideResult,
}

#[derive(Deserialize, Default, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
enum Rules {
    Chess,
    Chess960,
    KingOfTheHill,
    ThreeCheck,
    Crazyhouse,
    #[default]
    #[serde(other)]
    Unplayable,
}

#[derive(Deserialize, Default, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
enum SideResult {
    Win,
    Checkmated,
    Resigned,
    Timeout,
    Abandoned,
    Stalemate,
    KingOfTheHill,
    ThreeCheck,
    #[default]
    #[serde(other)]
    Drawn,
}

#[derive(Deserialize)]
struct Month {
    games: Vec<Value>,
}

fn speed(time_control: &str, time_class: &str) -> Speed {
    if time_class == "daily" {
        return Speed::Correspondence;
    }
    kchess_domain::time_control::speed_of(time_control)
        .or_else(|| Speed::from_key(time_class))
        .unwrap_or(Speed::Classical)
}

fn variant(rules: Rules) -> Option<Variant> {
    Some(match rules {
        Rules::Chess => Variant::Standard,
        Rules::Chess960 => Variant::Chess960,
        Rules::KingOfTheHill => Variant::KingOfTheHill,
        Rules::ThreeCheck => Variant::ThreeCheck,
        Rules::Crazyhouse => Variant::Crazyhouse,
        Rules::Unplayable => return None,
    })
}

fn status(loser: SideResult) -> GameStatus {
    match loser {
        SideResult::Checkmated => GameStatus::Mate,
        SideResult::Resigned => GameStatus::Resign,
        SideResult::Timeout => GameStatus::OutOfTime,
        SideResult::Abandoned => GameStatus::Timeout,
        SideResult::Stalemate => GameStatus::Stalemate,
        SideResult::KingOfTheHill | SideResult::ThreeCheck => GameStatus::VariantEnd,
        SideResult::Win | SideResult::Drawn => GameStatus::Draw,
    }
}

fn started_at(game: &Game) -> Option<i64> {
    let date = game.header("UTCDate")?;
    let mut day = date.split('.').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (day.next()??, day.next()??, day.next()??);
    let days = kchess_domain::calendar::days_from_civil(year, month, day)?;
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

fn opening(start: &str, sans: &[String]) -> Option<String> {
    let fen = rules::parse_fen(start).map(|setup| rules::make_setup_fen(&setup))?;
    let uci = san_to_uci(&fen, sans);
    opening_at("standard", &fen, &uci, uci.len() as f64).map(|named| named.name)
}

pub fn game_row(username: &str, game: &Value) -> Option<LichessGame> {
    let game = ArchiveGame::deserialize(game).ok()?;
    let id = game_id(&game.url)?;
    let variant = variant(game.rules)?;
    let parsed = parse_pgn(&game.pgn).into_iter().next()?;
    let (white, black) = (&game.white, &game.black);
    let is = |side: &Side| side.username.eq_ignore_ascii_case(username);
    let (color, player, opponent) = if is(white) {
        (Color::White, white, black)
    } else if is(black) {
        (Color::Black, black, white)
    } else {
        return None;
    };
    let (winner, status) = if white.result == SideResult::Win {
        (Some(Color::White), status(black.result))
    } else if black.result == SideResult::Win {
        (Some(Color::Black), status(white.result))
    } else {
        (None, status(white.result))
    };
    let speed = speed(&game.time_control, &game.time_class);
    let perf = if variant == Variant::Standard {
        Perf::Speed(speed)
    } else {
        Perf::Variant(variant)
    };
    let sans = parsed.main_line_sans();
    let start = kchess_domain::position::setup_fen(&parsed).unwrap_or(rules::INITIAL_FEN);
    let opening = (variant == Variant::Standard)
        .then(|| opening(start, &sans))
        .flatten();
    let ended_at = game.end_time.and_then(|s| s.checked_mul(1000));
    let started = started_at(&parsed).or(ended_at).unwrap_or(0);
    Some(LichessGame {
        account: account_of(username),
        id,
        created_at: started,
        last_move_at: ended_at.unwrap_or(started),
        rated: game.rated,
        speed: speed.into(),
        perf: perf.into(),
        status: status.into(),
        winner,
        color,
        opponent: opponent.username.clone(),
        opponent_rating: opponent.rating,
        player_rating: player.rating,
        rating_diff: None,
        opening,
        moves: sans.join(" "),
        pgn: Some(game.pgn),
    })
}

pub fn month_games(username: &str, body: &Value) -> Option<Vec<LichessGame>> {
    let month = Month::deserialize(body).ok()?;
    Some(
        month
            .games
            .iter()
            .filter_map(|game| game_row(username, game))
            .collect(),
    )
}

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
    use serde_json::json;

    fn row_of(username: &str, game: &Value) -> Option<Value> {
        game_row(username, game).map(|row| serde_json::to_value(row).unwrap())
    }

    fn result(word: &str) -> SideResult {
        SideResult::deserialize(json!(word)).unwrap()
    }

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
        let row = row_of("alice", &game("chess", "win", "resigned", PGN)).unwrap();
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
        let empty = PGN.replace("[TimeControl", "[FEN \"\"]\n[TimeControl");
        let row = row_of("alice", &game("chess", "win", "resigned", &empty)).unwrap();
        assert!(
            row["opening"]
                .as_str()
                .is_some_and(|name| name.starts_with("Sicilian Defense")),
            "{}",
            row["opening"]
        );
    }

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
            let row = row_of("alice", &game("chess", "win", "checkmated", &pgn)).expect("row");
            assert_eq!(row["createdAt"], json!(end_time * 1000), "{date} {time}");
        }
        let mut huge = game("chess", "win", "checkmated", PGN);
        huge["end_time"] = json!(i64::MAX);
        assert!(row_of("alice", &huge).is_some());
    }

    #[test]
    fn every_result_has_lichess_words() {
        for (word, expected) in [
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
            assert_eq!(status(result(word)).as_str(), expected, "{word}");
        }
        let drawn = row_of("alice", &game("chess", "agreed", "agreed", PGN)).unwrap();
        assert_eq!(drawn["winner"], Value::Null);
        assert_eq!(drawn["status"], "draw");
        let stalemate = row_of("alice", &game("chess", "stalemate", "stalemate", PGN)).unwrap();
        assert_eq!(stalemate["status"], "stalemate");
    }

    #[test]
    fn variants_keep_their_rules_and_the_rest_are_skipped() {
        let pgn960 = r#"[Event "Live Chess - Chess960"]
[SetUp "1"]
[FEN "bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR w HFhf - 0 1"]
[Result "*"]

1. d4 d5 *"#;
        let row = row_of("alice", &game("chess960", "win", "resigned", pgn960)).unwrap();
        assert_eq!(row["perf"], "chess960");
        assert_eq!(row["speed"], "blitz");
        assert_eq!(row["opening"], Value::Null);
        assert!(row["pgn"].as_str().unwrap().contains("[FEN \"bbqnnrkr"));
        for (rules, perf) in [
            ("kingofthehill", "kingOfTheHill"),
            ("threecheck", "threeCheck"),
            ("crazyhouse", "crazyhouse"),
        ] {
            let row = row_of("alice", &game(rules, "win", rules, PGN)).unwrap();
            assert_eq!(row["perf"], perf);
        }
        assert!(row_of("alice", &game("bughouse", "win", "resigned", PGN)).is_none());
        assert!(row_of("alice", &game("oddschess", "win", "resigned", PGN)).is_none());
    }

    #[test]
    fn speeds_follow_lichess_estimate() {
        assert_eq!(speed("15", "bullet").as_str(), "ultraBullet");
        assert_eq!(speed("60", "bullet").as_str(), "bullet");
        assert_eq!(speed("120+1", "bullet").as_str(), "bullet");
        assert_eq!(speed("180", "blitz").as_str(), "blitz");
        assert_eq!(speed("300+5", "blitz").as_str(), "rapid");
        assert_eq!(speed("600", "rapid").as_str(), "rapid");
        assert_eq!(speed("1500", "rapid").as_str(), "classical");
        assert_eq!(speed("1800+30", "rapid").as_str(), "classical");
        assert_eq!(speed("1/86400", "daily").as_str(), "correspondence");
        assert_eq!(speed("1/86400", "").as_str(), "correspondence");
        assert_eq!(speed("600", "daily").as_str(), "correspondence");
        assert_eq!(speed("29", "bullet").as_str(), "ultraBullet");
        assert_eq!(speed("30", "bullet").as_str(), "bullet");
        assert_eq!(speed("179", "bullet").as_str(), "bullet");
        assert_eq!(speed("180", "blitz").as_str(), "blitz");
        assert_eq!(speed("479", "blitz").as_str(), "blitz");
        assert_eq!(speed("480", "blitz").as_str(), "rapid");
        assert_eq!(speed("1499", "rapid").as_str(), "rapid");
    }

    #[test]
    fn a_daily_game_is_correspondence_with_its_own_ids() {
        let mut daily = game("chess", "win", "resigned", PGN);
        daily["url"] = json!("https://www.chess.com/game/daily/987654");
        daily["time_control"] = json!("1/259200");
        daily["time_class"] = json!("daily");
        let row = row_of("alice", &daily).unwrap();
        assert_eq!(row["id"], "cc-d987654");
        assert_eq!(row["speed"], "correspondence");
        assert_eq!(row["perf"], "correspondence");
    }

    #[test]
    fn a_month_keeps_the_players_playable_games_and_an_answer_without_games_is_none() {
        let body = json!({ "games": [
            game("chess", "win", "resigned", PGN),
            game("bughouse", "win", "resigned", PGN),
            { "url": 7 },
        ] });
        let games = month_games("alice", &body).unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].status, GameStatus::Resign);
        assert_eq!(games[0].perf, Perf::Speed(Speed::Blitz));
        assert_eq!(games[0].winner, Some(Color::White));
        assert_eq!(month_games("alice", &json!({ "archives": [] })), None);
    }

    #[test]
    fn archive_months_are_strict() {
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
