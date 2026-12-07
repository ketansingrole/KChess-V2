//! Patterns in the games synced to this computer: results by
//! colour, speed, opening, time of day, opponent strength and game length, accuracy where
//! games were reviewed, time use where they have clocks, and, from replaying the games, how
//! the endgames the tablebases decide went and the pawn structures reached
//! (`replayed_games`). Everything is read locally; nothing
//! is sent to Lichess.
//!
//! The report is made from rows, one a game (`Row`, `results`), and from what replaying,
//! clocks and reviews add (`Replays`, `Clocks`, `Mistakes`): the synced games' SQL here makes
//! them for an account, and `gamedb::insights` for a player of a game database, so both reports
//! mean the same.

use rusqlite::{Connection, params_from_iter, types::Value as Sql};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;

use shakmaty::san::San;
use shakmaty::variant::VariantPosition;
use shakmaty::{Chess, Color, Move, Position as _};
use shakmaty_syzygy::Tablebase;
use std::sync::Arc;

use super::decode::{Loose, into_object, object};
use super::sql::Sql as _;
use crate::host::{Host, Level};
use crate::tablebase::slips;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{
    AccuracyReport, BandRecord, Blunders, BlundersByTime, ByColor, ClockAt, EndgameGoal,
    EndgameRecord, EndgameReport, EndingRecord, GameDbStructure, GameRecord, InsightsQuery,
    InsightsReport, Judgment, MistakeRates, OpeningRecord, PhaseTime, SpeedRecord, StoredReview,
    Streaks, StructureRecord, StructureReport, TacticRecord, TacticsReport, TimeUseReport,
};
use kchess_domain::gamedb::patterns;
use kchess_domain::js;
use kchess_domain::js::truthy;
use kchess_domain::named::Named;
use kchess_domain::perf::Speed;
use kchess_domain::pgn::parse_pgn;
use kchess_domain::position::starting_position;
use kchess_domain::review::MoveVerdict;
use kchess_domain::tactics::{self, MissedTactic};
use kchess_domain::time_use::{PHASES, TimeUse, time_use};
use kchess_domain::variant::{VARIANTS, Variant};

const NEG_INF: f64 = f64::NEG_INFINITY;
const INF: f64 = f64::INFINITY;

/// Rating difference (opponent minus player) bands, with their labels.
const RATING_BANDS: [(&str, f64, f64); 5] = [
    ("Much weaker (−200 or less)", NEG_INF, -200.0),
    ("Weaker (−199 to −50)", -199.0, -50.0),
    ("Similar (±49)", -49.0, 49.0),
    ("Stronger (+50 to +199)", 50.0, 199.0),
    ("Much stronger (+200 or more)", 200.0, INF),
];

/// Game length bands in plies, with their labels.
const LENGTH_BANDS: [(&str, f64, f64); 4] = [
    ("Under 20 moves", 0.0, 39.0),
    ("20–39 moves", 40.0, 79.0),
    ("40–59 moves", 80.0, 119.0),
    ("60 moves or more", 120.0, INF),
];

pub const DAY_MS: f64 = 86_400_000.0;
pub const ROW_LIMIT: i64 = 20_000;
pub(crate) const REVIEW_LIMIT: i64 = 2_000;
/// The newest clocked games read for time use: each one's PGN is parsed and replayed.
pub(crate) const CLOCK_LIMIT: i64 = 2_000;
/// The newest games replayed for their endgames and pawn structures.
pub(crate) const REPLAY_LIMIT: i64 = 2_000;
/// The kinds of endgame listed, won and drawn each.
const ENDGAME_LINES: usize = 8;
/// The moves whose clocks are compared with the opponent's.
const CLOCK_MOVES: [usize; 2] = [20, 40];

/// Counts one game's `result` (`win`, `loss` or `draw`).
fn add(record: &mut GameRecord, result: &str) {
    record.total += 1;
    match result {
        "win" => record.win += 1,
        "loss" => record.loss += 1,
        _ => record.draw += 1,
    }
}

/// First-seen ordered entries with a hash index.
/// A linear scan here made grouping quadratic in the number of distinct speeds, openings or
/// endings (20k distinct opening names took hundreds of milliseconds).
struct Slots<T> {
    items: Vec<(String, T)>,
    index: std::collections::HashMap<String, usize>,
}

impl<T> Slots<T> {
    fn new() -> Self {
        Slots {
            items: Vec::new(),
            index: std::collections::HashMap::new(),
        }
    }

    fn slot(&mut self, key: &str, make: impl FnOnce() -> T) -> &mut T {
        if let Some(&index) = self.index.get(key) {
            return &mut self.items[index].1;
        }
        let index = self.items.len();
        self.items.push((key.to_string(), make()));
        self.index.insert(key.to_string(), index);
        &mut self.items[index].1
    }

    fn into_items(self) -> Vec<(String, T)> {
        self.items
    }
}

/// The filter clauses on `games`, optionally qualified (`g.`) for the review join.
fn clauses(query: &InsightsQuery, prefix: &str, now: f64) -> Result<(Vec<String>, Vec<Sql>)> {
    let mut clauses = vec![format!("{prefix}account = ?")];
    let mut params = vec![Sql::Text(query.account.clone())];
    if let Some(speed) = query.speed {
        clauses.push(format!("{prefix}speed = ?"));
        params.push(Sql::Text(speed.as_str().to_string()));
    }
    if let Some(rated) = query.rated {
        clauses.push(format!("{prefix}rated = ?"));
        params.push(Sql::Integer(i64::from(rated)));
    }
    if let Some(days) = query.days.filter(|days| *days > 0) {
        clauses.push(format!("{prefix}createdAt >= ?"));
        params.push(Sql::Real(now - days as f64 * DAY_MS));
    }
    // Lichess files a variant game under the variant (`perf`): standard chess, by default, leaves
    // them out, so their results and openings do not mix into it.
    match query.variant.map(Variant::as_str) {
        Some(variant) if variant != "standard" => {
            clauses.push(format!("{prefix}perf = ?"));
            params.push(Sql::Text(variant.to_string()));
        }
        _ => {
            let others = &VARIANTS[1..];
            let marks = vec!["?"; others.len()].join(", ");
            clauses.push(format!("{prefix}perf NOT IN ({marks})"));
            params.extend(others.iter().map(|key| Sql::Text((*key).to_string())));
        }
    }
    // In-progress games have no result yet.
    clauses.push(format!("{prefix}status NOT IN ('created', 'started')"));
    Ok((clauses, params))
}

/// What an Insights report for `query` is made from besides the games and reviews: the filter, the
/// tablebases its endgames are judged by, and the time zone its days and hours are counted in:
/// its offset from UTC now, in January and in July, so two zones with the same offset today but
/// another summer time are not taken for each other.
pub fn report_key(
    db: &Connection,
    query: &InsightsQuery,
    tables: Option<&Arc<Tablebase<Chess>>>,
) -> Result<String> {
    let offset: (i64, i64, i64) = db
        .query_row(
            "SELECT strftime('%s', 'now', 'localtime') - strftime('%s', 'now'),
                    strftime('%s', 'now', 'start of year', 'localtime')
                      - strftime('%s', 'now', 'start of year'),
                    strftime('%s', 'now', 'start of year', '+6 months', 'localtime')
                      - strftime('%s', 'now', 'start of year', '+6 months')",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .sql()?;
    let filter = serde_json::to_string(query)
        .map_err(|cause| CoreError::caused_by("Could not read that filter.", cause))?;
    Ok(format!("{filter} {:?} {offset:?}", tables.map(Arc::as_ptr)))
}

/// Until when a report for `query` made at `now` holds as time passes: when the oldest game in its
/// period leaves it. A report of every game, or of a period no game is in, holds until a game or
/// review changes.
pub fn unchanged_until(db: &Connection, query: &InsightsQuery, now: f64) -> Result<f64> {
    let Some(days) = query.days.filter(|days| *days > 0) else {
        return Ok(f64::INFINITY);
    };
    let (clauses, params) = clauses(query, "", now)?;
    let oldest: Option<f64> = db
        .query_row(
            &format!(
                "SELECT MIN(createdAt) FROM games WHERE {}",
                clauses.join(" AND ")
            ),
            params_from_iter(params.iter()),
            |row| row.get(0),
        )
        .sql()?;
    Ok(oldest.map_or(f64::INFINITY, |oldest| oldest + days as f64 * DAY_MS))
}

/// The variants other than standard the account has finished games in, in KChess's order.
fn played_variants(db: &Connection, query: &InsightsQuery) -> Result<Vec<Variant>> {
    let mut statement = db
        .prepare(
            "SELECT DISTINCT perf FROM games
             WHERE account = ? AND status NOT IN ('created', 'started')",
        )
        .sql()?;
    let played: Vec<String> = statement
        .query_map([&query.account], |row| row.get(0))
        .sql()?
        .collect::<std::result::Result<_, _>>()
        .sql()?;
    Ok(VARIANTS[1..]
        .iter()
        .copied()
        .filter(|key| played.iter().any(|perf| perf == key))
        .filter_map(Variant::from_key)
        .collect())
}

pub fn insights(
    host: &dyn Host,
    db: &Connection,
    query: &InsightsQuery,
    now: f64,
) -> Result<InsightsReport> {
    let (clauses, params) = clauses(query, "", now)?;
    let where_sql = clauses.join(" AND ");
    let sql = format!(
        "SELECT id, color, speed, status, opening, opponentRating, playerRating, createdAt,
          (CASE WHEN winner IS NULL THEN 'draw' WHEN winner = color THEN 'win' ELSE 'loss' END) AS result,
          strftime('%w %H', createdAt / 1000, 'unixepoch', 'localtime') AS dayhour,
          CASE WHEN moves = '' THEN 0 ELSE LENGTH(moves) - LENGTH(REPLACE(moves, ' ', '')) + 1 END AS plies
         FROM games WHERE {where_sql} ORDER BY createdAt DESC LIMIT {ROW_LIMIT}"
    );
    let mut statement = db.prepare(&sql).sql()?;
    let rows = statement
        .query_map(params_from_iter(params.iter()), |row| {
            let dayhour: Option<String> = row.get(9)?;
            let (weekday, hour) = dayhour
                .as_deref()
                .and_then(|text| text.split_once(' '))
                .map_or((-1, -1), |(day, hour)| {
                    (
                        day.parse::<i64>().unwrap_or(-1),
                        hour.parse::<i64>().unwrap_or(-1),
                    )
                });
            Ok(Row {
                color: row.get(1)?,
                speed: Some(row.get::<_, String>(2)?.into()),
                opening: row.get(4)?,
                opponent_rating: row.get(5)?,
                player_rating: row.get(6)?,
                result: row.get(8)?,
                weekday,
                hour,
                plies: row.get(10)?,
                status: row.get(3)?,
            })
        })
        .sql()?;
    let mut rows_out = Vec::new();
    for row in rows {
        rows_out.push(row.sql()?);
    }
    let mut report = results(&query.account, &rows_out)?;
    report.accuracy = accuracy_report(host, db, query, now)?;
    report.time_use = time_use_report(host, db, query, now)?;
    report.tactics = tactics_report(host, db, query, now)?;
    report.variants = played_variants(db, query)?;
    Ok(report)
}

/// The report of `account`'s games `rows`, newest first: their results overall and broken
/// down, and the streaks. Accuracy, time use, endgames, structures and variants are the
/// producer's to add.
pub fn results(account: &str, rows: &[Row]) -> Result<InsightsReport> {
    let mut tally = Tally::new();
    for row in rows.iter().rev() {
        tally.add(row)?;
    }
    Ok(tally.into_report(account, rows.len() as i64, streaks(rows)))
}

/// The longest runs of wins and of losses in games `rows`, newest first, and the current run:
/// wins counted up, losses down.
fn streaks(rows: &[Row]) -> Streaks {
    let mut longest_win = 0;
    let mut longest_loss = 0;
    let mut run = 0;
    let mut run_kind = String::new();
    // Rows are newest first; streaks are counted oldest first.
    for row in rows.iter().rev() {
        if row.result == run_kind {
            run += 1;
        } else {
            run_kind = row.result.clone();
            run = 1;
        }
        if run_kind == "win" {
            longest_win = longest_win.max(run);
        }
        if run_kind == "loss" {
            longest_loss = longest_loss.max(run);
        }
    }
    let current = match run_kind.as_str() {
        "win" => run,
        "loss" => -run,
        _ => 0,
    };
    Streaks {
        longest_win,
        longest_loss,
        current,
    }
}

/// The results of games so far, overall and broken down.
struct Tally {
    record: GameRecord,
    by_color: [GameRecord; 2],
    speeds: Slots<GameRecord>,
    /// Per opening family, its results and how many were played as White.
    openings: Slots<(GameRecord, i64)>,
    weekdays: Vec<GameRecord>,
    hours: Vec<GameRecord>,
    opponents: Vec<GameRecord>,
    lengths: Vec<GameRecord>,
    endings: Slots<GameRecord>,
}

impl Tally {
    fn new() -> Tally {
        Tally {
            record: GameRecord::default(),
            by_color: [GameRecord::default(), GameRecord::default()],
            speeds: Slots::new(),
            openings: Slots::new(),
            weekdays: (0..7).map(|_| GameRecord::default()).collect(),
            hours: (0..24).map(|_| GameRecord::default()).collect(),
            opponents: RATING_BANDS.iter().map(|_| GameRecord::default()).collect(),
            lengths: LENGTH_BANDS.iter().map(|_| GameRecord::default()).collect(),
            endings: Slots::new(),
        }
    }

    /// Counts one game; a game played as neither colour is refused.
    fn add(&mut self, row: &Row) -> Result<()> {
        add(&mut self.record, &row.result);
        let side = match row.color.as_str() {
            "white" => 0,
            "black" => 1,
            _ => {
                return Err(CoreError::new(format!(
                    "A saved game was played as \"{}\", which is neither white nor black.",
                    row.color
                )));
            }
        };
        add(&mut self.by_color[side], &row.result);
        if let Some(speed) = &row.speed {
            add(
                self.speeds.slot(speed.as_str(), GameRecord::default),
                &row.result,
            );
        }
        if let Some(opening) = row.opening.as_deref().filter(|o| !o.is_empty()) {
            // Group variations under their opening family: "Sicilian Defense: Najdorf" → "Sicilian Defense".
            let family = js::trim(opening.split(':').next().unwrap_or_default());
            let entry = self.openings.slot(family, || (GameRecord::default(), 0));
            add(&mut entry.0, &row.result);
            if row.color == "white" {
                entry.1 += 1;
            }
        }
        if (0..7).contains(&row.weekday) {
            add(&mut self.weekdays[row.weekday as usize], &row.result);
        }
        if (0..24).contains(&row.hour) {
            add(&mut self.hours[row.hour as usize], &row.result);
        }
        if let (Some(opponent), Some(player)) = (row.opponent_rating, row.player_rating)
            && opponent != 0.0
            && player != 0.0
        {
            let diff = opponent - player;
            if let Some(band) = RATING_BANDS
                .iter()
                .position(|(_, low, high)| diff >= *low && diff <= *high)
            {
                add(&mut self.opponents[band], &row.result);
            }
        }
        if let Some(band) = LENGTH_BANDS
            .iter()
            .position(|(_, low, high)| row.plies as f64 >= *low && row.plies as f64 <= *high)
        {
            add(&mut self.lengths[band], &row.result);
        }
        add(
            self.endings.slot(&row.status, GameRecord::default),
            &row.result,
        );
        Ok(())
    }

    /// The report of `total` games: speeds and endings most played first, the 25 openings most
    /// played at least twice.
    fn into_report(self, account: &str, total: i64, streaks: Streaks) -> InsightsReport {
        let mut by_speed = self.speeds.into_items();
        by_speed.sort_by_key(|a| std::cmp::Reverse(a.1.total));
        let mut by_opening: Vec<(String, (GameRecord, i64))> = self
            .openings
            .into_items()
            .into_iter()
            .filter(|(_, (record, _))| record.total >= 2)
            .collect();
        by_opening.sort_by_key(|a| std::cmp::Reverse((a.1).0.total));
        by_opening.truncate(25);
        let mut by_ending = self.endings.into_items();
        by_ending.sort_by_key(|a| std::cmp::Reverse(a.1.total));

        let band = |(label, _, _): &(&str, f64, f64), record: &GameRecord| BandRecord {
            label: (*label).to_string(),
            record: *record,
        };
        InsightsReport {
            account: account.to_string(),
            total,
            record: self.record,
            by_color: ByColor {
                white: self.by_color[0],
                black: self.by_color[1],
            },
            by_speed: by_speed
                .into_iter()
                .map(|(speed, record)| SpeedRecord {
                    speed: speed.into(),
                    record,
                })
                .collect(),
            by_opening: by_opening
                .into_iter()
                .map(|(name, (record, as_white))| OpeningRecord {
                    name,
                    record,
                    as_white,
                })
                .collect(),
            by_weekday: self.weekdays,
            by_hour: self.hours,
            by_opponent: RATING_BANDS
                .iter()
                .zip(&self.opponents)
                .map(|(b, r)| band(b, r))
                .collect(),
            by_length: LENGTH_BANDS
                .iter()
                .zip(&self.lengths)
                .map(|(b, r)| band(b, r))
                .collect(),
            endings: by_ending
                .into_iter()
                .map(|(status, record)| EndingRecord {
                    status: status.into(),
                    record,
                })
                .collect(),
            streaks,
            accuracy: None,
            time_use: None,
            tactics: None,
            endgames: None,
            structures: None,
            variants: Vec::new(),
        }
    }
}

/// What replaying the games `query` finds (the newest `REPLAY_LIMIT`) shows: how their
/// endgames went, by the first position at the player's move that `tables` decide (none
/// decided without tables), and the pawn structures each side reached and kept. Neither for a
/// variant. A game from a set-up position starts from its PGN's `FEN`; a game whose moves do
/// not replay is left out.
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub fn replayed_games(
    db: &Connection,
    query: &InsightsQuery,
    now: f64,
    tables: Option<&Tablebase<Chess>>,
) -> Result<(Option<EndgameReport>, Option<StructureReport>)> {
    replay(replay_rows(db, query, now)?.as_deref(), tables)
}

/// A game Insights replays: the player's side, its result for them, its PGN, whose headers give
/// the position it was set up from (none for the usual start), and its moves in SAN.
pub struct ReplayRow {
    you: Color,
    result: String,
    pgn: Option<String>,
    sans: String,
}

/// The games `query`'s endgames and structures come from, newest first; none for a variant. Only
/// these are read from the database: replaying them (`replay`) needs it no longer.
pub fn replay_rows(
    db: &Connection,
    query: &InsightsQuery,
    now: f64,
) -> Result<Option<Vec<ReplayRow>>> {
    if query
        .variant
        .is_some_and(|variant| variant != Variant::Standard)
    {
        return Ok(None);
    }
    let (clauses, params) = clauses(query, "", now)?;
    let where_sql = clauses.join(" AND ");
    let sql = format!(
        "SELECT color, moves, pgn,
           (CASE WHEN winner IS NULL THEN 'draw' WHEN winner = color THEN 'win' ELSE 'loss' END)
         FROM games WHERE {where_sql} ORDER BY createdAt DESC LIMIT {REPLAY_LIMIT}"
    );
    let mut statement = db.prepare(&sql).sql()?;
    let mut rows = statement.query(params_from_iter(params.iter())).sql()?;
    let mut read = Vec::new();
    while let Some(row) = rows.next().sql()? {
        let color: String = row.get(0).sql()?;
        read.push(ReplayRow {
            you: if color == "white" {
                Color::White
            } else {
                Color::Black
            },
            result: row.get(3).sql()?,
            pgn: row.get(2).sql()?,
            sans: row.get(1).sql()?,
        });
    }
    Ok(Some(read))
}

/// The endgames and structures of `rows` (none for a variant), as `tables` decide them.
pub fn replay(
    rows: Option<&[ReplayRow]>,
    tables: Option<&Tablebase<Chess>>,
) -> Result<(Option<EndgameReport>, Option<StructureReport>)> {
    let Some(rows) = rows else {
        return Ok((None, None));
    };
    let mut replays = Replays::default();
    for row in rows {
        let replayed = replayed(row.pgn.as_deref(), &row.sans);
        replays.add(row.you, &row.result, replayed, tables)?;
    }
    Ok(replays.report(tables.is_some()))
}

/// The games replayed for their endgames and pawn structures, newest first.
#[derive(Default)]
pub struct Replays {
    games: i64,
    won: Slots<EndgameRecord>,
    drawn: Slots<EndgameRecord>,
    yours: Slots<StructureRecord>,
    theirs: Slots<StructureRecord>,
}

impl<T> Default for Slots<T> {
    fn default() -> Self {
        Slots::new()
    }
}

impl Replays {
    /// One game the player had `you` in, with its `result` for them, from its start along its
    /// moves (none when they do not replay, which still counts the game): the structures it
    /// kept, and its endgame as `tables` decide it.
    pub fn add(
        &mut self,
        you: Color,
        result: &str,
        replayed: Option<(Chess, Vec<Move>)>,
        tables: Option<&Tablebase<Chess>>,
    ) -> Result<()> {
        self.games += 1;
        let Some((start, moves)) = replayed else {
            return Ok(());
        };
        for (structure, owner) in patterns::structures_held(&start, &moves) {
            let slots = if owner == you {
                &mut self.yours
            } else {
                &mut self.theirs
            };
            let structure = GameDbStructure::from(structure);
            let entry = slots.slot(&format!("{structure:?}"), || StructureRecord {
                structure,
                record: GameRecord::default(),
            });
            add(&mut entry.record, result);
        }
        let Some(tables) = tables else {
            return Ok(());
        };
        let scanned = slips::scan(start, &moves, you, tables)?;
        let Some((decided, material)) = scanned.reached else {
            return Ok(());
        };
        let (slots, goal) = match decided {
            2 => (&mut self.won, EndgameGoal::Win),
            0 => (&mut self.drawn, EndgameGoal::Draw),
            _ => return Ok(()),
        };
        let entry = slots.slot(&material, || EndgameRecord {
            material: material.clone(),
            record: GameRecord::default(),
            let_go: Vec::new(),
        });
        add(&mut entry.record, result);
        if let Some(slip) = scanned.slip.filter(|slip| slip.goal == goal) {
            entry.let_go.push(slip.fen());
        }
        Ok(())
    }

    /// Whether `REPLAY_LIMIT` games are in.
    pub fn full(&self) -> bool {
        self.games >= REPLAY_LIMIT
    }

    /// The endgames (decided only with `tables`) and the structures of the games added.
    pub fn report(self, tables: bool) -> (Option<EndgameReport>, Option<StructureReport>) {
        let endgame_lines = |slots: Slots<EndgameRecord>| {
            let mut lines: Vec<EndgameRecord> = slots
                .into_items()
                .into_iter()
                .map(|(_, line)| line)
                .collect();
            lines.sort_by_key(|line| std::cmp::Reverse(line.record.total));
            lines.truncate(ENDGAME_LINES);
            lines
        };
        let structure_lines = |slots: Slots<StructureRecord>| {
            let mut lines: Vec<StructureRecord> = slots
                .into_items()
                .into_iter()
                .map(|(_, line)| line)
                .collect();
            lines.sort_by_key(|line| std::cmp::Reverse(line.record.total));
            lines
        };
        let endgames = EndgameReport {
            tables,
            games: if tables { self.games } else { 0 },
            won: endgame_lines(self.won),
            drawn: endgame_lines(self.drawn),
        };
        let structures = StructureReport {
            games: self.games,
            yours: structure_lines(self.yours),
            theirs: structure_lines(self.theirs),
        };
        (Some(endgames), Some(structures))
    }
}

/// A synced game's start, the one its `pgn` sets up (by its rules, Chess960's castling too) or
/// the usual one, and its moves (`sans`) from there; none for a variant's start.
fn replayed(pgn: Option<&str>, sans: &str) -> Option<(Chess, Vec<Move>)> {
    let start = match pgn.and_then(|pgn| parse_pgn(pgn).into_iter().next()) {
        Some(game) => starting_position(&game)?,
        None => VariantPosition::Chess(Chess::default()),
    };
    let VariantPosition::Chess(mut pos) = start else {
        return None;
    };
    let start = pos.clone();
    let mut moves = Vec::new();
    for san in sans.split_whitespace() {
        let played = San::from_ascii(san.as_bytes()).ok()?.to_move(&pos).ok()?;
        pos.play_unchecked(played);
        moves.push(played);
    }
    Some((start, moves))
}

/// One finished game as the report counts it.
pub struct Row {
    /// The player's colour: `white` or `black`.
    pub color: String,
    /// Its speed as Lichess names it; none when its time control is unknown.
    pub speed: Option<Named<Speed>>,
    /// How it ended, as Lichess's status names it (`mate`, `resign`).
    pub status: String,
    pub opening: Option<String>,
    pub opponent_rating: Option<f64>,
    pub player_rating: Option<f64>,
    /// `win`, `loss` or `draw`, for the player.
    pub result: String,
    /// Sunday 0 to Saturday 6, and the hour, in local time; -1 when unknown.
    pub weekday: i64,
    pub hour: i64,
    pub plies: i64,
}

/// Accuracy and mistake counts of the reviewed games (by Lichess or locally), newest first.
/// None when no game in the filter has a finished review.
fn accuracy_report(
    host: &dyn Host,
    db: &Connection,
    query: &InsightsQuery,
    now: f64,
) -> Result<Option<AccuracyReport>> {
    let (clauses, params) = clauses(query, "g.", now)?;
    let where_sql = clauses.join(" AND ");
    let sql = format!(
        "SELECT g.color AS color, r.summary AS summary FROM games g JOIN reviews r ON r.key = (
           SELECT r2.key FROM game_reviews gr JOIN reviews r2 ON r2.key = gr.reviewKey
           WHERE gr.gameId = g.id AND r2.complete = 1 ORDER BY r2.updatedAt DESC LIMIT 1)
         WHERE {where_sql} AND r.complete = 1
         ORDER BY g.createdAt DESC LIMIT {REVIEW_LIMIT}"
    );
    let mut statement = db.prepare(&sql).sql()?;
    let rows = statement
        .query_map(params_from_iter(params.iter()), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .sql()?;
    let mut reviewed = Vec::new();
    for row in rows {
        reviewed.push(row.sql()?);
    }
    let mut mistakes = Mistakes::default();
    for (color, text) in &reviewed {
        mistakes.reviewed();
        // A summary that is not JSON, or is empty, is left out.
        let summary = match serde_json::from_str::<Value>(text) {
            Ok(Value::Null) => {
                host.log(Level::Debug, "insights", "Review summary is empty");
                continue;
            }
            Ok(summary) => summary,
            Err(cause) => {
                host.log(
                    Level::Debug,
                    "insights",
                    &format!("Review summary has invalid JSON: {cause}"),
                );
                continue;
            }
        };
        let sides: SummarySides = into_object(summary).unwrap_or_default();
        let Some(SummarySide(Some(side))) = sides.get(color.as_str()) else {
            continue;
        };
        mistakes.side(side.accuracy.0, side.acpl.0, side.counts());
    }
    Ok(mistakes.report())
}

/// A stored review summary's sides (`ReviewSummary`'s `white` and `black`) by the colour of the
/// game's row; a summary that is not an object has none.
type SummarySides = HashMap<String, SummarySide>;

/// One side of a stored summary; None when it is falsy, and left out.
struct SummarySide(Option<SideFigures>);

impl<'de> Deserialize<'de> for SummarySide {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let side = Value::deserialize(deserializer)?;
        Ok(SummarySide(
            truthy(Some(&side)).then(|| object(&side).unwrap_or_default()),
        ))
    }
}

/// What the accuracy report reads of a side (`ReviewSide`); one that is not an object has none
/// of it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct SideFigures {
    accuracy: Loose<f64>,
    acpl: Loose<f64>,
    /// Each counted as `Number(count)` reads any value.
    inaccuracy: Option<Value>,
    mistake: Option<Value>,
    blunder: Option<Value>,
}

impl SideFigures {
    /// Inaccuracies, mistakes and blunders.
    fn counts(&self) -> [f64; 3] {
        [&self.inaccuracy, &self.mistake, &self.blunder].map(|count| count_of(count.as_ref()))
    }
}

/// The reviewed games' accuracy and mistakes, summed.
#[derive(Default)]
pub struct Mistakes {
    games: i64,
    accuracy_sum: f64,
    accuracy_games: u32,
    acpl_sum: f64,
    acpl_games: u32,
    /// Inaccuracies, mistakes and blunders.
    counts: [f64; 3],
}

impl Mistakes {
    /// One more reviewed game, counted whether or not its side's figures can be read.
    pub fn reviewed(&mut self) {
        self.games += 1;
    }

    /// The player's side of a reviewed game: its accuracy, its average centipawn loss, and its
    /// inaccuracies, mistakes and blunders.
    pub fn side(&mut self, accuracy: Option<f64>, acpl: Option<f64>, counts: [f64; 3]) {
        if let Some(accuracy) = accuracy {
            self.accuracy_sum += accuracy;
            self.accuracy_games += 1;
        }
        if let Some(acpl) = acpl {
            self.acpl_sum += acpl;
            self.acpl_games += 1;
        }
        for (sum, count) in self.counts.iter_mut().zip(counts) {
            *sum += count;
        }
    }

    /// None without a reviewed game.
    pub fn report(&self) -> Option<AccuracyReport> {
        if self.games == 0 {
            return None;
        }
        let games = self.games as f64;
        let [inaccuracy, mistake, blunder] = self.counts;
        Some(AccuracyReport {
            games: self.games,
            average: (self.accuracy_games > 0)
                .then(|| self.accuracy_sum / f64::from(self.accuracy_games)),
            acpl: (self.acpl_games > 0).then(|| self.acpl_sum / f64::from(self.acpl_games)),
            per_game: MistakeRates {
                inaccuracy: inaccuracy / games,
                mistake: mistake / games,
                blunder: blunder / games,
            },
        })
    }

    /// Whether `REVIEW_LIMIT` games are in.
    pub fn full(&self) -> bool {
        self.games >= REVIEW_LIMIT
    }
}

/// Time use across the clocked games.
#[derive(Default)]
pub struct Clocks {
    games: i64,
    /// Results of games where the player's clock fell under a tenth of its start, and of the rest.
    trouble: GameRecord,
    spare: GameRecord,
    /// The player's moves and seconds in each phase.
    phase_moves: [i64; 3],
    phase_seconds: [f64; 3],
    /// At each of `CLOCK_MOVES`: the games that reached it, and the player's and the opponent's
    /// clocks summed as percentages of the start.
    clock_at: [(i64, f64, f64); 2],
    /// Reviewed games, and their moves played short of time and with time to spare.
    reviewed: i64,
    blunders_short: Blunders,
    blunders_spare: Blunders,
}

impl Clocks {
    /// One game: the player's side, its result, its clock and its review's move labels.
    pub fn add(
        &mut self,
        white: bool,
        result: &str,
        time: &TimeUse,
        verdicts: Option<&[MoveVerdict]>,
    ) {
        self.games += 1;
        let mine = |ply: usize| time.white(ply) == white;
        let plies = time.clocks.len();
        let short = (0..plies)
            .filter(|&ply| mine(ply))
            .any(|ply| time.clocks[ply].is_some_and(|clock| clock < time.initial / 10.0));
        if short {
            add(&mut self.trouble, result);
        } else {
            add(&mut self.spare, result);
        }
        for ply in (0..plies).filter(|&ply| mine(ply)) {
            if let Some(spent) = time.spent(ply) {
                let phase = time.phase(ply);
                self.phase_moves[phase] += 1;
                self.phase_seconds[phase] += spent;
            }
        }
        // A side's nth move is its nth ply: the first side's at 2(n-1), the other's one later.
        let first_white = time.white(0);
        let nth = |side_white: bool, n: usize| 2 * (n - 1) + usize::from(side_white != first_white);
        for (slot, &n) in self.clock_at.iter_mut().zip(CLOCK_MOVES.iter()) {
            let at = |side_white: bool| time.clocks.get(nth(side_white, n)).copied().flatten();
            if let (Some(own), Some(other)) = (at(white), at(!white)) {
                slot.0 += 1;
                slot.1 += 100.0 * own / time.initial;
                slot.2 += 100.0 * other / time.initial;
            }
        }
        if let Some(verdicts) = verdicts {
            self.reviewed += 1;
            for ply in (0..plies.min(verdicts.len())).filter(|&ply| mine(ply)) {
                let Some(short) = time.short_before(ply) else {
                    continue;
                };
                let bucket = if short {
                    &mut self.blunders_short
                } else {
                    &mut self.blunders_spare
                };
                bucket.moves += 1;
                if verdicts[ply].judgment == Some(Judgment::Blunder) {
                    bucket.blunders += 1;
                }
            }
        }
    }

    pub(crate) fn report(&self) -> TimeUseReport {
        let total: f64 = self.phase_seconds.iter().sum();
        let phases = PHASES
            .iter()
            .enumerate()
            .filter(|&(phase, _)| self.phase_moves[phase] > 0)
            .map(|(phase, name)| PhaseTime {
                phase: *name,
                moves: self.phase_moves[phase],
                seconds: self.phase_seconds[phase] / self.phase_moves[phase] as f64,
                share: (total > 0.0).then(|| 100.0 * self.phase_seconds[phase] / total),
            })
            .collect();
        let clock_at = CLOCK_MOVES
            .iter()
            .zip(self.clock_at.iter())
            .filter(|(_, (games, _, _))| *games > 0)
            .map(|(n, (games, own, other))| ClockAt {
                at_move: *n as i64,
                games: *games,
                player: own / *games as f64,
                opponent: other / *games as f64,
            })
            .collect();
        TimeUseReport {
            games: self.games,
            trouble: self.trouble,
            spare: self.spare,
            phases,
            clock_at,
            blunders: (self.reviewed > 0).then_some(BlundersByTime {
                games: self.reviewed,
                short: self.blunders_short,
                spare: self.blunders_spare,
            }),
        }
    }

    /// None without a clocked game.
    pub fn finish(&self) -> Option<TimeUseReport> {
        (self.games > 0).then(|| self.report())
    }

    /// Whether `CLOCK_LIMIT` games are in.
    pub fn full(&self) -> bool {
        self.games >= CLOCK_LIMIT
    }
}

/// How the clock was used in the newest real-time games whose PGN has clocks: results when
/// short of time, time per move by phase, the clock against the opponent's, and blunders short
/// of time and with time to spare where a game was reviewed. None without a clocked game.
fn time_use_report(
    host: &dyn Host,
    db: &Connection,
    query: &InsightsQuery,
    now: f64,
) -> Result<Option<TimeUseReport>> {
    let (clauses, params) = clauses(query, "g.", now)?;
    let where_sql = clauses.join(" AND ");
    const CORRESPONDENCE: &str = Speed::Correspondence.as_str();
    let sql = format!(
        "SELECT g.color, g.pgn,
           (CASE WHEN g.winner IS NULL THEN 'draw' WHEN g.winner = g.color THEN 'win' ELSE 'loss' END),
           (SELECT r.data FROM game_reviews gr JOIN reviews r ON r.key = gr.reviewKey
            WHERE gr.gameId = g.id AND r.complete = 1 ORDER BY r.updatedAt DESC LIMIT 1)
         FROM games g
         WHERE {where_sql} AND g.pgn LIKE '%[%clk %' AND g.speed != '{CORRESPONDENCE}'
         ORDER BY g.createdAt DESC LIMIT {CLOCK_LIMIT}"
    );
    let mut statement = db.prepare(&sql).sql()?;
    let rows = statement
        .query_map(params_from_iter(params.iter()), |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })
        .sql()?;
    let mut clocks = Clocks::default();
    for row in rows {
        let (color, pgn, result, review) = row.sql()?;
        let Some(time) = time_use(&pgn) else {
            continue;
        };
        // A review that cannot be read or analysed leaves the game's moves unlabelled.
        let analysed = review
            .and_then(|data| serde_json::from_str::<StoredReview>(&data).ok())
            .and_then(|data| match super::reviews::analyse_stored(&data) {
                Ok(analysis) => Some(analysis),
                Err(cause) => {
                    host.log(
                        Level::Debug,
                        "insights",
                        &format!("Review left out of time use: {cause}"),
                    );
                    None
                }
            });
        let verdicts = analysed.as_ref().map(|analysis| analysis.moves.as_slice());
        clocks.add(color == "white", &result, &time, verdicts);
    }
    Ok(clocks.finish())
}

/// The tactics behind the player's mistakes and blunders, across reviewed games.
#[derive(Default)]
pub(crate) struct Tactics {
    games: i64,
    /// Each kind's moves, and the results of the games it was in (each game once).
    kinds: std::collections::BTreeMap<MissedTactic, (i64, GameRecord)>,
}

impl Tactics {
    /// One reviewed game: its review, the review's verdicts, the player's side and its result.
    pub(crate) fn add(
        &mut self,
        review: &StoredReview,
        verdicts: &[MoveVerdict],
        side: Color,
        result: &str,
    ) {
        self.games += 1;
        let mut seen = std::collections::BTreeSet::new();
        for (_, tactic) in tactics::missed_in(review, verdicts, side) {
            let (moves, record) = self.kinds.entry(tactic).or_default();
            *moves += 1;
            if seen.insert(tactic) {
                add(record, result);
            }
        }
    }

    /// None without a reviewed game.
    pub(crate) fn report(self) -> Option<TacticsReport> {
        let games = self.games;
        let mut kinds: Vec<TacticRecord> = self
            .kinds
            .into_iter()
            .map(|(tactic, (moves, record))| TacticRecord {
                tactic,
                moves,
                record,
            })
            .collect();
        // Most often first; a tie keeps the kinds' own order.
        kinds.sort_by_key(|kind| std::cmp::Reverse(kind.moves));
        (games > 0).then_some(TacticsReport { games, kinds })
    }
}

/// The tactics behind the player's mistakes and blunders in the newest reviewed games. None
/// without a reviewed game.
fn tactics_report(
    host: &dyn Host,
    db: &Connection,
    query: &InsightsQuery,
    now: f64,
) -> Result<Option<TacticsReport>> {
    let mut tactics = Tactics::default();
    for (review, color, result) in reviewed_games(db, query, now)? {
        // A review that cannot be read or analysed is left out.
        let analysed = match serde_json::from_str::<StoredReview>(&review)
            .map_err(|cause| cause.to_string())
            .and_then(|review| {
                kchess_domain::review::analyse(&review).map(|analysis| (review, analysis))
            }) {
            Ok(analysed) => analysed,
            Err(cause) => {
                host.log(
                    Level::Debug,
                    "insights",
                    &format!("Review left out of tactics: {cause}"),
                );
                continue;
            }
        };
        let (review, analysis) = analysed;
        let side = if color == "white" {
            Color::White
        } else {
            Color::Black
        };
        tactics.add(&review, &analysis.moves, side, &result);
    }
    Ok(tactics.report())
}

/// The newest reviewed games in `query`'s filter, as `REVIEW_LIMIT` reads them: each one's
/// latest finished review (its stored JSON), the player's colour and the game's result.
pub(crate) fn reviewed_games(
    db: &Connection,
    query: &InsightsQuery,
    now: f64,
) -> Result<Vec<(String, String, String)>> {
    let (clauses, params) = clauses(query, "g.", now)?;
    let where_sql = clauses.join(" AND ");
    let sql = format!(
        "SELECT r.data, g.color,
           (CASE WHEN g.winner IS NULL THEN 'draw' WHEN g.winner = g.color THEN 'win' ELSE 'loss' END)
         FROM games g JOIN reviews r ON r.key = (
           SELECT r2.key FROM game_reviews gr JOIN reviews r2 ON r2.key = gr.reviewKey
           WHERE gr.gameId = g.id AND r2.complete = 1 ORDER BY r2.updatedAt DESC LIMIT 1)
         WHERE {where_sql} AND r.complete = 1
         ORDER BY g.createdAt DESC LIMIT {REVIEW_LIMIT}"
    );
    let mut statement = db.prepare(&sql).sql()?;
    let rows = statement
        .query_map(params_from_iter(params.iter()), |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .sql()?;
    let mut games = Vec::new();
    for row in rows {
        games.push(row.sql()?);
    }
    Ok(games)
}

/// A count; absent or null is 0.
fn count_of(value: Option<&Value>) -> f64 {
    match value {
        None | Some(Value::Null) => 0.0,
        other => js::to_number(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A report of a period holds until its oldest game is older than the period; one of every
    /// game, or of a period with no game, until the games change.
    #[test]
    fn a_report_of_a_period_holds_until_its_oldest_game_leaves_it() {
        crate::store::in_memory(|ctx| {
            ctx.db
                .execute_batch(
                    "INSERT INTO accounts (username, connected) VALUES ('Alice', 1);
                     INSERT INTO games (account, id, createdAt, lastMoveAt, rated, speed, perf,
                       status, color, opponent, moves)
                     VALUES ('Alice', 'old', 1000, 1000, 1, 'blitz', 'blitz', 'mate', 'white',
                       'X', ''),
                       ('Alice', 'new', 5000, 5000, 1, 'blitz', 'blitz', 'mate', 'white', 'X', '');",
                )
                .unwrap();
            let query = |days| InsightsQuery {
                account: "Alice".into(),
                speed: None,
                rated: None,
                days,
                variant: None,
            };
            let now = 2.0 * DAY_MS;
            assert_eq!(
                unchanged_until(ctx.db, &query(Some(2)), now).unwrap(),
                1000.0 + 2.0 * DAY_MS
            );
            assert_eq!(
                unchanged_until(ctx.db, &query(None), now).unwrap(),
                f64::INFINITY
            );
            assert_eq!(
                unchanged_until(ctx.db, &query(Some(1)), 10.0 * DAY_MS).unwrap(),
                f64::INFINITY,
                "no game is in the period"
            );
        });
    }

    type Figures = (Option<u64>, Option<u64>, [u64; 3]);

    /// The side's figures as the accuracy report read them before, field by field (None: left
    /// out); numbers as bits, so NaN compares equal.
    fn side_by_value(summary: &Value, color: &str) -> Option<Figures> {
        let side = summary.get(color).filter(|s| truthy(Some(s)))?;
        Some((
            side.get("accuracy")
                .and_then(Value::as_f64)
                .map(f64::to_bits),
            side.get("acpl").and_then(Value::as_f64).map(f64::to_bits),
            [
                count_of(side.get("inaccuracy")).to_bits(),
                count_of(side.get("mistake")).to_bits(),
                count_of(side.get("blunder")).to_bits(),
            ],
        ))
    }

    fn side_by_record(summary: &Value, color: &str) -> Option<Figures> {
        let sides: SummarySides = into_object(summary.clone()).unwrap_or_default();
        let SummarySide(Some(side)) = sides.get(color)? else {
            return None;
        };
        Some((
            side.accuracy.0.map(f64::to_bits),
            side.acpl.0.map(f64::to_bits),
            side.counts().map(f64::to_bits),
        ))
    }

    /// A stored summary, its sides missing a field or with one of another shape, is read as the
    /// field-by-field reader read it, for either colour (and one no summary has).
    #[test]
    fn review_summaries_read_as_before() {
        use serde_json::json;
        // A summary as `reviews::write_review` stores it (`ReviewSummary`).
        let side =
            json!({ "accuracy": 91.5, "acpl": 23, "inaccuracy": 2, "mistake": 1, "blunder": 0 });
        let recorded = json!({
            "key": "0123456789abcdef", "source": "local", "engine": "Stockfish 17",
            "complete": true, "white": side, "black": { "inaccuracy": 4, "mistake": 0, "blunder": 2 },
        });
        let odd = [
            json!(null),
            json!(true),
            json!(false),
            json!(0),
            json!(12),
            json!(-1.5),
            json!(u64::MAX),
            json!(""),
            json!("3"),
            json!(" 4 "),
            json!("x"),
            json!([]),
            json!([5]),
            json!([1, 2]),
            json!({}),
            json!({ "accuracy": 50 }),
        ];
        let mut sides = vec![side.clone()];
        for key in ["accuracy", "acpl", "inaccuracy", "mistake", "blunder"] {
            let mut missing = side.clone();
            missing.as_object_mut().unwrap().remove(key);
            sides.push(missing);
            for value in &odd {
                let mut changed = side.clone();
                changed[key] = value.clone();
                sides.push(changed);
            }
        }
        sides.extend(odd.iter().cloned());
        let mut summaries = vec![recorded.clone(), json!([recorded.clone()])];
        summaries.extend(odd.iter().cloned());
        for side in sides {
            let mut changed = recorded.clone();
            changed["white"] = side;
            summaries.push(changed);
        }
        let mut black_missing = recorded.clone();
        black_missing.as_object_mut().unwrap().remove("black");
        summaries.push(black_missing);
        for summary in &summaries {
            for color in ["white", "black", "key", "complete", "purple"] {
                assert_eq!(
                    side_by_record(summary, color),
                    side_by_value(summary, color),
                    "{color} of {summary}"
                );
            }
        }
        assert_eq!(
            side_by_record(&recorded, "white"),
            Some((
                Some(91.5f64.to_bits()),
                Some(23f64.to_bits()),
                [2f64.to_bits(), 1f64.to_bits(), 0f64.to_bits()]
            ))
        );
    }

    /// An empty `[FEN ""]` is the usual start: such a game once went unreplayed.
    #[test]
    fn an_empty_fen_tag_replays_from_the_usual_start() {
        let pgn = "[Event \"x\"]\n[FEN \"\"]\n\n1. e4 e5 *";
        let (start, moves) = replayed(Some(pgn), "e4 e5").expect("replayed");
        assert_eq!(start.board(), Chess::default().board());
        assert_eq!(moves.len(), 2);
    }
}
