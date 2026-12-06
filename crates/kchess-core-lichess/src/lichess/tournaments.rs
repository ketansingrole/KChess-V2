//! Arena and Swiss tournaments: the list the timeline shows (with the account's teams' arenas and
//! Swiss events), one tournament with its leaderboard, a finished arena's results and a team
//! battle's teams, the arenas a player made or played, joining and leaving, and organising:
//! creating, editing and ending arenas and Swiss events, a team battle's teams, a Swiss round's
//! start, and an event's games and TRF.
//!
//! Lichess's answers are read into typed shapes (`decode`): a required key must be present and
//! well typed, an optional key may be absent but not null (where null is allowed, it reads as
//! absent), and unknown keys pass. A listing skips entries it cannot read;
//! an arena's extras are kept only when all of them read. Eligibility (`playable`, `problem`)
//! follows the Board API rules in `kchess_domain`.

use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::{Number, Value};

use super::accounts::{Lichess, Reply, path_segment};
use super::client::{Auth, Lane, TextLimit};
use super::decode::{Entries, List, Loose, Millis, Text, each, present, read};
use super::online::js_number;
use crate::host::Level;
use kchess_contracts::error::{CoreError, ErrorKind, Result as CoreResult};
pub use kchess_contracts::types::{
    NewArena, NewSwiss, PlayedTournament, TeamBattle, TeamPlayer, TeamStanding, TournamentClock,
    TournamentClocks, TournamentCondition, TournamentDetail, TournamentExtras, TournamentFeatured,
    TournamentGame, TournamentList, TournamentMe, TournamentPlayer, TournamentPodium,
    TournamentStanding, TournamentStats, TournamentSummary, TournamentTeam, TournamentVerdicts,
};
use kchess_contracts::types::{TournamentStatus, TournamentSystem, UsageKind};
use kchess_domain::color::Color;
use kchess_domain::js;
use kchess_domain::named::Named;
use kchess_domain::variant::Variant;
use tokio_util::sync::CancellationToken;

/* ── Lichess's shapes (see `decode` for the key rules) ─────────────────── */

/// A key string, or `{ key, name? }`.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawVariant {
    Key(Text<40>),
    Object {
        key: Text<40>,
        #[serde(default, deserialize_with = "present")]
        name: Option<Text<40>>,
    },
}

impl RawVariant {
    /// The key and its name.
    fn into_parts(self) -> (Named<Variant>, String) {
        match self {
            RawVariant::Key(key) => (Named::from(key.0.as_str()), key.0),
            RawVariant::Object { key, name } => {
                let name = name.map_or_else(|| key.0.clone(), String::from);
                (Named::from(key.0), name)
            }
        }
    }
}

#[derive(Deserialize)]
struct RawPerf {
    key: Text<30>,
}

#[derive(Deserialize)]
struct RawSchedule {
    #[serde(default, deserialize_with = "present")]
    freq: Option<Text<20>>,
}

#[derive(Deserialize)]
struct RawRating {
    rating: Number,
}

/// An entry of the arena list.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawArena {
    id: Text<12>,
    full_name: Text<120>,
    status: Number,
    variant: RawVariant,
    rated: bool,
    clock: TournamentClock,
    #[serde(default, deserialize_with = "present")]
    minutes: Option<Number>,
    nb_players: Number,
    starts_at: Millis,
    #[serde(default, deserialize_with = "present")]
    finishes_at: Option<Millis>,
    #[serde(default, deserialize_with = "present")]
    perf: Option<RawPerf>,
    #[serde(default)]
    schedule: Option<RawSchedule>,
    #[serde(default)]
    max_rating: Option<RawRating>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum SwissStatus {
    Created,
    Started,
    Finished,
}

/// A Swiss start: ISO 8601 text, or milliseconds.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawDate {
    Iso(String),
    Millis(Millis),
}

#[derive(Deserialize)]
struct RawNextRound {
    #[serde(default, deserialize_with = "present", rename = "in")]
    in_seconds: Option<Number>,
}

#[derive(Deserialize)]
struct RawVerdict {
    condition: Text<200>,
    verdict: Text<200>,
}

#[derive(Deserialize)]
struct RawVerdicts {
    accepted: bool,
    list: Vec<RawVerdict>,
}

impl From<RawVerdicts> for TournamentVerdicts {
    fn from(raw: RawVerdicts) -> TournamentVerdicts {
        TournamentVerdicts {
            accepted: raw.accepted,
            list: raw
                .list
                .into_iter()
                .map(|entry| TournamentCondition {
                    condition: entry.condition.into(),
                    verdict: entry.verdict.into(),
                })
                .collect(),
        }
    }
}

/// A Swiss event, in a team's list or on its own.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawSwiss {
    id: Text<12>,
    name: Text<120>,
    status: SwissStatus,
    variant: RawVariant,
    rated: bool,
    clock: TournamentClock,
    #[serde(default, deserialize_with = "present")]
    round: Option<Number>,
    #[serde(default, deserialize_with = "present")]
    nb_rounds: Option<Number>,
    nb_players: Number,
    starts_at: RawDate,
    #[serde(default, deserialize_with = "present")]
    next_round: Option<RawNextRound>,
    #[serde(default, deserialize_with = "present")]
    verdicts: Option<RawVerdicts>,
    #[serde(default)]
    created_by: Option<Text<40>>,
}

#[derive(Deserialize)]
struct RawSheet {
    #[serde(default, deserialize_with = "present")]
    scores: Option<Text<400>>,
    #[serde(default, deserialize_with = "present")]
    fire: Option<bool>,
}

/// A leaderboard row.
#[derive(Deserialize)]
struct RawStanding {
    rank: Number,
    #[serde(default, deserialize_with = "present")]
    name: Option<Text<40>>,
    #[serde(default, deserialize_with = "present")]
    username: Option<Text<40>>,
    #[serde(default)]
    title: Option<Text<8>>,
    #[serde(default, deserialize_with = "present")]
    rating: Option<Number>,
    #[serde(default, deserialize_with = "present")]
    score: Option<Number>,
    #[serde(default, deserialize_with = "present")]
    points: Option<Number>,
    #[serde(default, deserialize_with = "present")]
    sheet: Option<RawSheet>,
    #[serde(default)]
    performance: Option<Number>,
    #[serde(default)]
    team: Option<Text<80>>,
}

/// `{ name, rating?, rank? }`.
#[derive(Deserialize)]
struct RawRankedPlayer {
    name: Text<40>,
    #[serde(default, deserialize_with = "present")]
    rating: Option<Number>,
    #[serde(default, deserialize_with = "present")]
    rank: Option<Number>,
}

impl From<RawRankedPlayer> for TournamentPlayer {
    fn from(raw: RawRankedPlayer) -> TournamentPlayer {
        TournamentPlayer {
            name: raw.name.into(),
            rating: raw.rating,
            rank: raw.rank,
        }
    }
}

/// A side of a duel: `{ n, r?, k? }`.
#[derive(Deserialize)]
struct RawDuelSide {
    n: Text<40>,
    #[serde(default, deserialize_with = "present")]
    r: Option<Number>,
    #[serde(default, deserialize_with = "present")]
    k: Option<Number>,
}

impl From<RawDuelSide> for TournamentPlayer {
    fn from(raw: RawDuelSide) -> TournamentPlayer {
        TournamentPlayer {
            name: raw.n.into(),
            rating: raw.r,
            rank: raw.k,
        }
    }
}

#[derive(Deserialize)]
struct RawDuel {
    id: Text<12>,
    p: (RawDuelSide, RawDuelSide),
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Side {
    White,
    Black,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawFeatured {
    id: Text<12>,
    fen: Text<100>,
    #[serde(default, deserialize_with = "present")]
    orientation: Option<Side>,
    #[serde(default, deserialize_with = "present")]
    last_move: Option<Text<8>>,
    white: RawRankedPlayer,
    black: RawRankedPlayer,
    #[serde(default, deserialize_with = "present")]
    c: Option<TournamentClocks>,
}

#[derive(Deserialize)]
struct RawPodiumEntry {
    name: Text<40>,
    rank: Number,
    #[serde(default, deserialize_with = "present")]
    rating: Option<Number>,
    #[serde(default, deserialize_with = "present")]
    score: Option<Number>,
    #[serde(default, deserialize_with = "present")]
    performance: Option<Number>,
}

/// The extras of an arena detail, read as one.
#[derive(Deserialize)]
struct RawExtras {
    #[serde(default)]
    featured: Option<RawFeatured>,
    #[serde(default, deserialize_with = "present")]
    duels: Option<Vec<RawDuel>>,
    #[serde(default)]
    podium: Option<Vec<RawPodiumEntry>>,
    #[serde(default)]
    stats: Option<TournamentStats>,
}

/// The arena list: started, upcoming and recently finished arenas.
#[derive(Default, Deserialize)]
struct RawArenaList {
    #[serde(default)]
    started: List<RawArena>,
    #[serde(default)]
    created: List<RawArena>,
    #[serde(default)]
    finished: List<RawArena>,
}

/// `{ id?, name }`: a player as a team battle names them.
#[derive(Deserialize)]
struct RawLightUser {
    name: Text<40>,
    #[serde(default)]
    title: Option<Text<8>>,
}

/// A team battle's teams: `{ id: [name, flair] }` as an arena's detail sends them (`[id]` for
/// a team Lichess could not look up; a bare name as older answers did), or the ids alone (a
/// listing's `ArenaTournament`). 2026-12-03: only the bare name was read, so a battle's detail
/// read as an arena's and its teams went unshown (`simulation::tournaments`).
#[derive(Deserialize)]
#[serde(untagged)]
enum RawBattleTeams {
    Named(Entries<RawTeamName>),
    Ids(Vec<String>),
}

/// A battle team's name: `[name, flair]`, or a bare name.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawTeamName {
    Parts(Vec<Option<String>>),
    Name(String),
}

impl RawTeamName {
    fn name(self) -> Option<String> {
        match self {
            RawTeamName::Parts(parts) => parts.into_iter().next().flatten(),
            RawTeamName::Name(name) => Some(name),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTeamBattle {
    teams: RawBattleTeams,
    #[serde(default)]
    nb_leaders: Loose<Number>,
    /// The battle's teams the signed-in account is in.
    #[serde(default)]
    join_with: Loose<Vec<String>>,
}

/// A team of a team battle's standings.
#[derive(Deserialize)]
struct RawTeamStanding {
    rank: Number,
    id: Text<80>,
    score: Number,
    #[serde(default)]
    players: List<RawTeamPlayer>,
}

#[derive(Deserialize)]
struct RawTeamPlayer {
    user: RawLightUser,
    #[serde(default)]
    score: Option<Number>,
}

#[derive(Deserialize)]
struct RawTeamStandings {
    teams: Vec<RawTeamStanding>,
}

/// A player's place in an arena they played.
#[derive(Deserialize)]
struct RawPlace {
    rank: Number,
    score: Number,
    games: Number,
    #[serde(default)]
    performance: Option<Number>,
}

/// An arena a player played (`ArenaTournamentPlayed`).
#[derive(Deserialize)]
struct RawPlayed {
    tournament: RawArena,
    player: RawPlace,
}

/// An arena on its own (`GET` or `POST /api/tournament`): a string variant, an ISO start date and
/// `isFinished`/`secondsToStart` in place of a status. Every key is optional, and one of another
/// shape reads as absent.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawArenaDetail {
    #[serde(default)]
    id: Loose<Text<12>>,
    #[serde(default)]
    full_name: Loose<String>,
    #[serde(default)]
    clock: Loose<TournamentClock>,
    #[serde(default)]
    variant: Loose<String>,
    #[serde(default)]
    is_finished: Loose<bool>,
    #[serde(default)]
    seconds_to_start: Loose<Number>,
    #[serde(default)]
    seconds_to_finish: Loose<Number>,
    #[serde(default)]
    rated: Loose<bool>,
    #[serde(default)]
    minutes: Loose<Number>,
    #[serde(default)]
    nb_players: Loose<Number>,
    #[serde(default)]
    starts_at: Loose<String>,
    #[serde(default)]
    description: Loose<String>,
    #[serde(default)]
    berserkable: Loose<bool>,
    #[serde(default)]
    standing: Loose<RawStandingPage>,
    #[serde(default)]
    me: Loose<RawMe>,
    #[serde(default)]
    verdicts: Loose<RawArenaVerdicts>,
    #[serde(default)]
    created_by: Loose<Text<40>>,
    #[serde(default)]
    team_battle: Loose<RawTeamBattle>,
}

#[derive(Deserialize)]
struct RawStandingPage {
    #[serde(default)]
    players: List<RawStanding>,
}

/// The account's place in an arena.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawMe {
    #[serde(default)]
    rank: Loose<Number>,
    #[serde(default)]
    withdraw: Loose<bool>,
    #[serde(default)]
    game_id: Loose<String>,
}

/// An arena's entry conditions: kept only with a list; its texts are cut, not refused.
#[derive(Deserialize)]
struct RawArenaVerdicts {
    #[serde(default)]
    accepted: Loose<bool>,
    list: List<RawArenaVerdict>,
}

#[derive(Deserialize)]
struct RawArenaVerdict {
    #[serde(default)]
    condition: Loose<String>,
    #[serde(default)]
    verdict: Loose<String>,
}

/* ── Eligibility and dates ─────────────────────────────────────────────── */

/// `compatibility(clock, variant)`: whether KChess can play the games through the Board API.
fn compatibility(clock: &TournamentClock, variant: &Named<Variant>) -> (bool, Option<String>) {
    if variant.played().is_none() {
        return (
            false,
            Some(format!("KChess cannot show {variant} games yet.")),
        );
    }
    let minutes = clock.limit.as_f64().unwrap_or(0.0) / 60.0;
    let increment = clock.increment.as_f64().unwrap_or(0.0);
    if !kchess_domain::records::time_control::can_board_seek(minutes, increment) {
        return (
            false,
            Some(
                "Lichess lets third-party apps play only Rapid and Classical tournament games (this is faster)."
                    .into(),
            ),
        );
    }
    (true, None)
}

/// `Date.parse(text) || 0` for the ISO 8601 forms Lichess sends (`YYYY-MM-DD`, with an optional
/// time, fraction and offset). Anything else is 0, as an unreadable date is. A bare date or a
/// time without an offset is read as UTC.
pub(crate) fn parse_date(text: &str) -> i64 {
    kchess_domain::calendar::parse_iso_millis(text).unwrap_or(0)
}

/* ── Readers of the Lichess answers ───────────────────────────────────── */

/// The summary of an entry of the arena list.
fn arena_summary(arena: RawArena) -> TournamentSummary {
    let (variant_key, variant_name) = arena.variant.into_parts();
    let (playable, problem) = compatibility(&arena.clock, &variant_key);
    TournamentSummary {
        id: arena.id.into(),
        system: TournamentSystem::Arena,
        name: arena.full_name.into(),
        status: arena_status(&arena.status),
        variant: variant_key,
        variant_name,
        rated: arena.rated,
        clock: arena.clock,
        minutes: arena.minutes,
        round: None,
        nb_rounds: None,
        nb_players: arena.nb_players,
        starts_at: arena.starts_at.0,
        finishes_at: arena.finishes_at.map(|at| at.0),
        team: None,
        playable,
        problem,
        perf: arena.perf.map(|perf| Named::from(perf.key.0)),
        freq: arena
            .schedule
            .and_then(|schedule| schedule.freq)
            .map(String::from),
        max_rating: arena.max_rating.map(|max| max.rating),
    }
}

/// `STATUS` of the arena list: Lichess's status numbers (10 created, 20 started, 30 finished).
fn arena_status(status: &Number) -> TournamentStatus {
    match status.as_f64() {
        Some(20.0) => TournamentStatus::Started,
        Some(30.0) => TournamentStatus::Finished,
        _ => TournamentStatus::Created,
    }
}

/// The Swiss parts a summary does not keep, for a detail.
struct SwissExtras {
    verdicts: Option<RawVerdicts>,
    next_round: Option<RawNextRound>,
    created_by: Option<String>,
}

/// The summary and the Swiss extras of an entry.
fn swiss_read(raw: RawSwiss, team: Option<TournamentTeam>) -> (TournamentSummary, SwissExtras) {
    let RawSwiss {
        id,
        name,
        status,
        variant,
        rated,
        clock,
        round,
        nb_rounds,
        nb_players,
        starts_at,
        next_round,
        verdicts,
        created_by,
    } = raw;
    let (variant_key, variant_name) = variant.into_parts();
    let (playable, problem) = compatibility(&clock, &variant_key);
    let summary = TournamentSummary {
        id: id.into(),
        system: TournamentSystem::Swiss,
        name: name.into(),
        status: match status {
            SwissStatus::Created => TournamentStatus::Created,
            SwissStatus::Started => TournamentStatus::Started,
            SwissStatus::Finished => TournamentStatus::Finished,
        },
        variant: variant_key,
        variant_name,
        rated,
        clock,
        minutes: None,
        round,
        nb_rounds,
        nb_players,
        starts_at: match starts_at {
            RawDate::Iso(date) => parse_date(&date),
            RawDate::Millis(at) => at.0,
        },
        finishes_at: None,
        team,
        playable,
        problem,
        perf: None,
        freq: None,
        max_rating: None,
    };
    (
        summary,
        SwissExtras {
            verdicts,
            next_round,
            created_by: created_by.map(String::from),
        },
    )
}

/// A leaderboard row.
fn standing_of(row: &RawStanding) -> TournamentStanding {
    let (scores, fire) = row.sheet.as_ref().map_or((None, None), |sheet| {
        (
            sheet.scores.as_ref().map(|scores| scores.0.clone()),
            sheet.fire,
        )
    });
    TournamentStanding {
        rank: row.rank.clone(),
        name: row
            .name
            .as_ref()
            .or(row.username.as_ref())
            .map_or_else(|| "?".into(), |name| name.0.clone()),
        title: row.title.as_ref().map(|title| title.0.clone()),
        rating: row.rating.clone(),
        score: row.score.clone().or_else(|| row.points.clone()),
        sheet: scores,
        fire,
        performance: row.performance.clone(),
        team: row.team.as_ref().map(|team| team.0.clone()),
    }
}

/// The featured game, the games in progress, the podium and the totals of an
/// arena. The schema is checked as one: when any part is unreadable, none of them is kept.
#[doc(hidden)]
pub fn arena_extras(raw: &Value) -> TournamentExtras {
    let Some(extras) = read::<RawExtras>(raw) else {
        return TournamentExtras::default();
    };
    let featured = extras.featured.map(|f| TournamentFeatured {
        id: f.id.into(),
        // Lichess sends the board and side to move only.
        fen: format!(
            "{} - - 0 1",
            f.fen.split(' ').take(2).collect::<Vec<_>>().join(" ")
        ),
        orientation: match f.orientation {
            Some(Side::Black) => Color::Black,
            Some(Side::White) | None => Color::White,
        },
        last_move: f.last_move.map(String::from),
        white: f.white.into(),
        black: f.black.into(),
        clocks: f.c,
    });
    TournamentExtras {
        featured,
        duels: extras.duels.map(|duels| {
            duels
                .into_iter()
                .take(30)
                .map(|duel| TournamentGame {
                    id: duel.id.into(),
                    white: duel.p.0.into(),
                    black: duel.p.1.into(),
                })
                .collect()
        }),
        podium: extras.podium.map(|entries| {
            entries
                .into_iter()
                .take(3)
                .map(|entry| TournamentPodium {
                    name: entry.name.into(),
                    rank: entry.rank,
                    rating: entry.rating,
                    score: entry.score,
                    performance: entry.performance,
                })
                .collect()
        }),
        stats: extras.stats,
    }
}

/// A short reason for the Swiss list, never Lichess's raw response. Only a refused login asks
/// to connect again: a 403 for another reason did, and reconnecting changed nothing.
fn team_problem(cause: &CoreError) -> &'static str {
    match cause.kind {
        Some(ErrorKind::Login) => ". Connect the account again to allow it.",
        Some(ErrorKind::RateLimited) => ". Lichess asked to slow down.",
        _ => ".",
    }
}

/// The first `max` UTF-16 units of `text`, as every Lichess text is cut.
fn first_units(text: &str, max: usize) -> String {
    js::slice_utf16(text, max).to_string()
}

/* ── The calls ─────────────────────────────────────────────────────────── */

/// The tournaments of the timeline (`tournaments`). Arenas are listed for everyone; with an
/// account, its teams' upcoming arenas and Swiss events are listed too (signed in), and the teams
/// it leads.
pub async fn tournaments(lichess: &Lichess, account: &str) -> CoreResult<TournamentList> {
    let raw: Loose<RawArenaList> = lichess
        .client()
        .get(
            "/api/tournament",
            &lichess.client().counted(account, UsageKind::Tournament),
        )
        .read_json()
        .await?;
    let RawArenaList {
        started,
        created,
        finished,
    } = raw.0.unwrap_or_default();
    // Recently finished arenas stay on the timeline, faded, for context.
    let mut arenas: Vec<TournamentSummary> = [started, created, finished]
        .into_iter()
        .flat_map(|list| list.0.into_iter().flatten())
        .filter_map(|entry| entry.0.map(arena_summary))
        .collect();
    let mut events = TeamEvents::default();
    let teams = if account.is_empty() {
        Ok(())
    } else {
        team_events(lichess, account, &mut events).await
    };
    let TeamEvents {
        arenas: team_arenas,
        mut swiss,
        led_teams,
        mut problems,
    } = events;
    // A team's arena the public list also has is listed once, as the team's.
    arenas.retain(|arena| !team_arenas.iter().any(|team| team.id == arena.id));
    arenas.extend(team_arenas);
    if let Err(cause) = teams {
        lichess.host().log(
            Level::Warn,
            "tournaments",
            &format!("Could not load teams: {account} {}", cause.message),
        );
        problems.push(format!(
            "Couldn’t load the teams of @{account}{}",
            team_problem(&cause)
        ));
    }
    arenas.sort_by_key(|tournament| tournament.starts_at);
    swiss.sort_by_key(|tournament| tournament.starts_at);
    Ok(TournamentList {
        arenas,
        swiss,
        problems,
        led_teams,
    })
}

/// What the account's teams add to the timeline.
#[derive(Default)]
struct TeamEvents {
    arenas: Vec<TournamentSummary>,
    swiss: Vec<TournamentSummary>,
    led_teams: Vec<TournamentTeam>,
    problems: Vec<String>,
}

/// The upcoming arenas and Swiss events of the account's teams (the first eight teams), and the
/// teams it leads. A team whose events cannot be read adds a problem and the others still load.
async fn team_events(lichess: &Lichess, account: &str, events: &mut TeamEvents) -> CoreResult<()> {
    let teams = super::teams::teams_of(lichess, account, UsageKind::Tournament).await?;
    // Lichess asks for one request at a time; a few teams are plenty.
    for raw_team in teams.into_iter().take(8) {
        let leads = raw_team
            .leaders
            .iter()
            .any(|leader| leader.eq_ignore_ascii_case(account));
        let team = TournamentTeam {
            id: raw_team.id,
            name: raw_team.name,
        };
        if leads {
            events.led_teams.push(team.clone());
        }
        let upcoming = |summary: &TournamentSummary| summary.status != TournamentStatus::Finished;
        // A malformed line fails the team's read as it arrives.
        let outcome = team_swiss(lichess, account, &team.id, Some(&team)).await;
        let swiss_failed = outcome.is_err();
        match outcome {
            Ok(summaries) => events.swiss.extend(summaries.into_iter().filter(upcoming)),
            Err(cause) => {
                lichess.host().log(
                    Level::Warn,
                    "tournaments",
                    &format!("Could not load Swiss events: {} {}", team.id, cause.message),
                );
                events.problems.push(format!(
                    "Couldn’t load Swiss events of {}{}",
                    team.name,
                    team_problem(&cause)
                ));
            }
        }
        let outcome = team_arenas(lichess, account, &team.id, Some(&team)).await;
        match outcome {
            Ok(summaries) => events.arenas.extend(summaries.into_iter().filter(upcoming)),
            Err(cause) => {
                lichess.host().log(
                    Level::Warn,
                    "tournaments",
                    &format!("Could not load team arenas: {} {}", team.id, cause.message),
                );
                // One line a team: a failed Swiss list already named it.
                if swiss_failed {
                    continue;
                }
                events.problems.push(format!(
                    "Couldn’t load arenas of {}{}",
                    team.name,
                    team_problem(&cause)
                ));
            }
        }
    }
    Ok(())
}

/// How many of a team's latest arenas and Swiss events are read.
const TEAM_EVENTS: &str = "10";

/// The latest Swiss events of the team `id` (ten at most), finished ones too, counted against
/// `account`; each names `team` when given. An unreadable event is left out.
pub(crate) async fn team_swiss(
    lichess: &Lichess,
    account: &str,
    id: &str,
    team: Option<&TournamentTeam>,
) -> CoreResult<Vec<TournamentSummary>> {
    let path = format!("/api/team/{}/swiss", path_segment(id));
    lichess
        .client()
        .get(
            &path,
            &lichess.client().counted(account, UsageKind::Tournament),
        )
        .query(&[("max", TEAM_EVENTS)])
        .records("tournament", usize::MAX, |raw: Loose<RawSwiss>| {
            Some(swiss_read(raw.0?, team.cloned()).0)
        })
        .await
}

/// The latest arenas of the team `id` (ten at most), finished ones too, as `team_swiss` reads
/// its Swiss events.
pub(crate) async fn team_arenas(
    lichess: &Lichess,
    account: &str,
    id: &str,
    team: Option<&TournamentTeam>,
) -> CoreResult<Vec<TournamentSummary>> {
    let path = format!("/api/team/{}/arena", path_segment(id));
    lichess
        .client()
        .get(
            &path,
            &lichess.client().counted(account, UsageKind::Tournament),
        )
        .query(&[("max", TEAM_EVENTS)])
        .records("tournament", usize::MAX, |raw: Loose<RawArena>| {
            let mut summary = arena_summary(raw.0?);
            summary.team = team.cloned();
            Some(summary)
        })
        .await
}

/// One tournament with its leaderboard (`tournament`). As `account` it also says whether you are
/// in it, when the account has a login; without one the answer is anonymous.
pub async fn tournament(
    lichess: &Lichess,
    system: TournamentSystem,
    id: &str,
    account: &str,
    page: u32,
) -> CoreResult<TournamentDetail> {
    Ok(tournament_signed(lichess, system, id, account, page)
        .await?
        .0)
}

/// `tournament`, and whether it was asked with the account's login: only then does its missing
/// place (`me`) say the account is not in it.
pub async fn tournament_signed(
    lichess: &Lichess,
    system: TournamentSystem,
    id: &str,
    account: &str,
    page: u32,
) -> CoreResult<(TournamentDetail, bool)> {
    let auth = lichess.optional_login(account, UsageKind::Tournament).await;
    let detail = if system == TournamentSystem::Arena {
        arena_detail(lichess, id, page, &auth).await
    } else {
        swiss_detail(lichess, id, &auth).await
    }?;
    Ok((detail, auth.signed()))
}

async fn arena_detail(
    lichess: &Lichess,
    id: &str,
    page: u32,
    auth: &Auth,
) -> CoreResult<TournamentDetail> {
    let path = format!("/api/tournament/{}", path_segment(id));
    let raw: Value = lichess
        .client()
        .get(&path, auth)
        .query(&[("page", page.to_string())])
        .read_json()
        .await?;
    let detail: RawArenaDetail = raw
        .is_object()
        .then(|| read(&raw))
        .flatten()
        .ok_or_else(|| CoreError::new("Lichess sent an unreadable tournament."))?;
    let summary = arena_detail_summary(id, &detail)
        .ok_or_else(|| CoreError::new("Lichess sent an unreadable tournament clock."))?;
    let standing: Vec<TournamentStanding> = detail
        .standing
        .0
        .iter()
        .flat_map(|standing| each(&standing.players))
        .map(standing_of)
        .take(50)
        .collect();
    let me = detail.me.0.map(|me| TournamentMe {
        rank: me.rank.0,
        withdraw: me.withdraw.0 == Some(true),
        game_id: me.game_id.0,
    });
    let verdicts = detail.verdicts.0.map(|verdicts| TournamentVerdicts {
        accepted: verdicts.accepted.0 == Some(true),
        list: each(&verdicts.list)
            .take(10)
            .map(|entry| TournamentCondition {
                condition: first_units(entry.condition.0.as_deref().unwrap_or_default(), 200),
                verdict: first_units(entry.verdict.0.as_deref().unwrap_or_default(), 200),
            })
            .collect(),
    });
    Ok(TournamentDetail {
        summary,
        description: detail
            .description
            .0
            .as_deref()
            .map(|text| first_units(text, 2000)),
        seconds_to_start: detail.seconds_to_start.0,
        seconds_to_finish: detail.seconds_to_finish.0,
        berserkable: Some(detail.berserkable.0 == Some(true)),
        standing,
        standing_page: Some(Number::from(page)),
        me,
        verdicts,
        next_round_in: None,
        created_by: detail.created_by.0.map(String::from),
        team_battle: detail.team_battle.0.map(team_battle),
        extras: arena_extras(&raw),
    })
}

/// The summary of one arena as Lichess sends it on its own. None when its clock is unreadable.
fn arena_detail_summary(id: &str, detail: &RawArenaDetail) -> Option<TournamentSummary> {
    let clock = detail.clock.0.clone()?;
    let variant_key: Named<Variant> = detail
        .variant
        .0
        .as_deref()
        .map_or(Named::Known(Variant::Standard), Named::from);
    let status = if detail.is_finished.0 == Some(true) {
        TournamentStatus::Finished
    } else if detail
        .seconds_to_start
        .0
        .as_ref()
        .and_then(Number::as_f64)
        .is_some_and(|seconds| seconds != 0.0)
    {
        TournamentStatus::Created
    } else {
        TournamentStatus::Started
    };
    let (playable, problem) = compatibility(&clock, &variant_key);
    let starts_at = detail.starts_at.0.as_deref().map_or(0, parse_date);
    // Lichess sends an arena's start and length, not its end. Without it, a joined arena was
    // kept a day, and help stayed locked that long once it ended unseen (2026-12-03).
    let finishes_at = detail
        .minutes
        .0
        .as_ref()
        .and_then(Number::as_f64)
        .filter(|minutes| starts_at > 0 && *minutes > 0.0)
        .map(|minutes| starts_at + (minutes * 60_000.0) as i64);
    Some(TournamentSummary {
        id: id.to_string(),
        system: TournamentSystem::Arena,
        name: first_units(detail.full_name.0.as_deref().unwrap_or(id), 120),
        status,
        variant_name: variant_key.as_str().to_string(),
        variant: variant_key,
        // Rated unless Lichess says it is not.
        rated: detail.rated.0 != Some(false),
        clock,
        minutes: detail.minutes.0.clone(),
        round: None,
        nb_rounds: None,
        nb_players: detail
            .nb_players
            .0
            .clone()
            .unwrap_or_else(|| Number::from(0)),
        starts_at,
        finishes_at,
        team: None,
        playable,
        problem,
        perf: None,
        freq: None,
        max_rating: None,
    })
}

async fn swiss_detail(lichess: &Lichess, id: &str, auth: &Auth) -> CoreResult<TournamentDetail> {
    let path = format!("/api/swiss/{}", path_segment(id));
    let raw: Loose<RawSwiss> = lichess.client().get(&path, auth).read_json().await?;
    let raw = raw
        .0
        .ok_or_else(|| CoreError::new("Lichess sent details KChess could not read."))?;
    let (summary, swiss) = swiss_read(raw, None);
    let results = format!("/api/swiss/{}/results", path_segment(id));
    let standing = lichess
        .client()
        .get(&results, auth)
        .query(&[("nb", "50")])
        .records("standing", usize::MAX, |raw: Loose<RawStanding>| {
            raw.0.as_ref().map(standing_of)
        })
        .await?;
    Ok(TournamentDetail {
        summary,
        description: None,
        seconds_to_start: None,
        seconds_to_finish: None,
        berserkable: None,
        standing,
        standing_page: None,
        me: None,
        verdicts: swiss.verdicts.map(TournamentVerdicts::from),
        next_round_in: swiss.next_round.and_then(|next| next.in_seconds),
        created_by: swiss.created_by,
        team_battle: None,
        extras: TournamentExtras::default(),
    })
}

/// Joins a tournament as `account`. An arena is joined with pairing as soon as
/// possible; the password is sent only when given, and the team a team battle is joined with
/// (Lichess refuses a first join of one without it: "Missing team"). `NeedsReconnect` when the
/// login is missing or lacks the tournament permission.
pub async fn join_tournament(
    lichess: &Lichess,
    system: TournamentSystem,
    id: &str,
    account: &str,
    password: Option<&str>,
    team: Option<&str>,
) -> CoreResult<Reply<()>> {
    let team = team
        .filter(|team| !team.is_empty() && system == TournamentSystem::Arena)
        .map(str::to_string);
    let path = format!("/api/{}/{}/join", system_path(system), path_segment(id));
    let password = password
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let pair_me = (system == TournamentSystem::Arena).then(|| "true".to_string());
    lichess
        .as_account(account, UsageKind::Tournament, |auth| async move {
            let mut form: Vec<(&str, &str)> = Vec::new();
            if let Some(password) = password.as_deref() {
                form.push(("password", password));
            }
            if let Some(pair_me) = pair_me.as_deref() {
                form.push(("pairMeAsap", pair_me));
            }
            if let Some(team) = team.as_deref() {
                form.push(("team", team));
            }
            lichess
                .client()
                .post(&path, &auth)
                .form(&form)
                .read_json::<IgnoredAny>()
                .await
                .map(|_| ())
        })
        .await
}

/// Withdraws `account` from a tournament.
pub async fn leave_tournament(
    lichess: &Lichess,
    system: TournamentSystem,
    id: &str,
    account: &str,
) -> CoreResult<Reply<()>> {
    let path = format!("/api/{}/{}/withdraw", system_path(system), path_segment(id));
    lichess
        .as_account(account, UsageKind::Tournament, |auth| async move {
            lichess
                .client()
                .post(&path, &auth)
                .form::<&str, &str>(&[])
                .read_json::<IgnoredAny>()
                .await
                .map(|_| ())
        })
        .await
}

/// The form fields of an arena to create. An unset field is left out,
/// and a start date replaces the wait.
#[doc(hidden)]
pub fn arena_form(arena: &NewArena) -> Vec<(&'static str, String)> {
    let mut form: Vec<(&'static str, String)> = Vec::new();
    if let Some(name) = arena.name.as_deref().filter(|name| !name.is_empty()) {
        form.push(("name", name.to_string()));
    }
    form.push(("clockTime", js_number(arena.clock_time)));
    form.push(("clockIncrement", js_number(arena.clock_increment)));
    form.push(("minutes", js_number(arena.minutes)));
    // A start date (other than 0) replaces the wait.
    let has_start = arena.start_date.is_some_and(|date| date != 0);
    if let Some(wait) = arena.wait_minutes.filter(|_| !has_start) {
        form.push(("waitMinutes", js_number(wait)));
    }
    if let Some(date) = arena.start_date {
        form.push(("startDate", date.to_string()));
    }
    form.push(("variant", arena.variant.as_str().to_string()));
    form.push(("rated", arena.rated.to_string()));
    if let Some(password) = arena.password.as_deref().filter(|value| !value.is_empty()) {
        form.push(("password", password.to_string()));
    }
    if let Some(description) = arena
        .description
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        form.push(("description", description.to_string()));
    }
    form
}

/// Creates an arena run by `account`. A login made before tournaments were
/// requested must reconnect (`NeedsReconnect`).
pub async fn create_tournament(
    lichess: &Lichess,
    account: &str,
    arena: &NewArena,
) -> CoreResult<Reply<TournamentSummary>> {
    let form = arena_form(arena);
    lichess
        .as_account(account, UsageKind::Tournament, |auth| async move {
            let raw: Value = lichess
                .client()
                .post("/api/tournament", &auth)
                .form(&form)
                .read_json()
                .await?;
            arena_answer(&raw).ok_or_else(|| {
                CoreError::new("Lichess created the arena but sent details KChess could not read.")
            })
        })
        .await
}

/// The arena Lichess answers a creation or an update with: on its own (as
/// `GET /api/tournament/{id}` sends it), or as an entry of the arena list.
fn arena_answer(raw: &Value) -> Option<TournamentSummary> {
    read::<RawArena>(raw).map(arena_summary).or_else(|| {
        let detail: RawArenaDetail = raw.is_object().then(|| read(raw))??;
        let id = String::from(detail.id.0.clone()?);
        (!id.is_empty())
            .then(|| arena_detail_summary(&id, &detail))
            .flatten()
    })
}

/// The path piece of a system's endpoints: `tournament` (arenas) or `swiss`.
fn system_path(system: TournamentSystem) -> &'static str {
    if system == TournamentSystem::Arena {
        "tournament"
    } else {
        "swiss"
    }
}

/// A team battle's teams as the contract names them: a team's name, or its id without one.
fn team_battle(raw: RawTeamBattle) -> TeamBattle {
    let teams = match raw.teams {
        RawBattleTeams::Named(Entries(teams)) => teams
            .into_iter()
            .map(|(id, name)| TournamentTeam {
                name: name.name().unwrap_or_else(|| id.clone()),
                id,
            })
            .collect(),
        RawBattleTeams::Ids(ids) => ids
            .into_iter()
            .map(|id| TournamentTeam {
                name: id.clone(),
                id,
            })
            .collect(),
    };
    TeamBattle {
        teams,
        nb_leaders: raw.nb_leaders.0,
        join_with: raw.join_with.0.unwrap_or_default(),
    }
}

/// Edits an arena `account` made: the same fields as its creation. `NeedsReconnect` when the login
/// is missing or lacks the tournament permission.
pub async fn update_tournament(
    lichess: &Lichess,
    account: &str,
    id: &str,
    arena: &NewArena,
) -> CoreResult<Reply<TournamentSummary>> {
    let form = arena_form(arena);
    let path = format!("/api/tournament/{}", path_segment(id));
    lichess
        .as_account(account, UsageKind::Tournament, |auth| async move {
            let raw: Value = lichess
                .client()
                .post(&path, &auth)
                .form(&form)
                .read_json()
                .await?;
            arena_answer(&raw).ok_or_else(|| {
                CoreError::new("Lichess changed the arena but sent details KChess could not read.")
            })
        })
        .await
}

/// Ends an arena or a Swiss event `account` made.
pub async fn terminate_tournament(
    lichess: &Lichess,
    system: TournamentSystem,
    id: &str,
    account: &str,
) -> CoreResult<Reply<()>> {
    let path = format!(
        "/api/{}/{}/terminate",
        system_path(system),
        path_segment(id)
    );
    lichess
        .as_account(account, UsageKind::Tournament, |auth| async move {
            lichess
                .client()
                .post(&path, &auth)
                .form::<&str, &str>(&[])
                .read_json::<IgnoredAny>()
                .await
                .map(|_| ())
        })
        .await
}

/// Sets the teams of a team battle `account` made (every team: one left out leaves the battle),
/// and how many leaders of each team score.
pub async fn update_team_battle(
    lichess: &Lichess,
    account: &str,
    id: &str,
    teams: &[String],
    leaders: u64,
) -> CoreResult<Reply<()>> {
    let path = format!("/api/tournament/team-battle/{}", path_segment(id));
    let form = [
        ("teams", teams.join(",")),
        ("nbLeaders", leaders.to_string()),
    ];
    lichess
        .as_account(account, UsageKind::Tournament, |auth| async move {
            lichess
                .client()
                .post(&path, &auth)
                .form(&form)
                .read_json::<IgnoredAny>()
                .await
                .map(|_| ())
        })
        .await
}

/// A finished arena's results, best first: the first `nb` players, with each one's performance.
pub async fn tournament_results(
    lichess: &Lichess,
    id: &str,
    nb: u64,
) -> CoreResult<Vec<TournamentStanding>> {
    let path = format!("/api/tournament/{}/results", path_segment(id));
    lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Tournament))
        .query(&[("nb", nb.to_string())])
        .lane(Lane::Export)
        .records("result", usize::MAX, |raw: Loose<RawStanding>| {
            raw.0.as_ref().map(standing_of)
        })
        .await
}

/// A team battle's teams, best first, with their top players.
pub async fn tournament_teams(lichess: &Lichess, id: &str) -> CoreResult<Vec<TeamStanding>> {
    let path = format!("/api/tournament/{}/teams", path_segment(id));
    let raw: RawTeamStandings = lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Tournament))
        .read_json()
        .await?;
    Ok(raw
        .teams
        .into_iter()
        .map(|team| TeamStanding {
            rank: team.rank,
            id: team.id.into(),
            score: team.score,
            players: each(&team.players)
                .map(|player| TeamPlayer {
                    name: player.user.name.0.clone(),
                    title: player.user.title.as_ref().map(|title| title.0.clone()),
                    score: player.score.clone(),
                })
                .collect(),
        })
        .collect())
}

/// How many of a player's arenas are listed.
const PLAYER_ARENAS: usize = 30;

/// The arenas `username` made, the last starting first.
pub async fn created_tournaments(
    lichess: &Lichess,
    username: &str,
) -> CoreResult<Vec<TournamentSummary>> {
    let path = format!("/api/user/{}/tournament/created", path_segment(username));
    lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Tournament))
        .query(&[("nb", PLAYER_ARENAS.to_string())])
        .lane(Lane::Export)
        .records("tournament", PLAYER_ARENAS, |raw: Loose<RawArena>| {
            raw.0.map(arena_summary)
        })
        .await
}

/// The arenas `username` played, the last first, with their rank, score and performance.
pub async fn played_tournaments(
    lichess: &Lichess,
    username: &str,
) -> CoreResult<Vec<PlayedTournament>> {
    let path = format!("/api/user/{}/tournament/played", path_segment(username));
    lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Tournament))
        .query(&[
            ("nb", PLAYER_ARENAS.to_string()),
            ("performance", "true".to_string()),
        ])
        .lane(Lane::Export)
        .records("tournament", PLAYER_ARENAS, |raw: Loose<RawPlayed>| {
            let raw = raw.0?;
            Some(PlayedTournament {
                tournament: arena_summary(raw.tournament),
                rank: raw.player.rank,
                score: raw.player.score,
                games: raw.player.games,
                performance: raw.player.performance,
            })
        })
        .await
}

/// The form fields of a Swiss event to create or edit. An unset field is left out.
pub(crate) fn swiss_form(swiss: &NewSwiss) -> Vec<(&'static str, String)> {
    let mut form: Vec<(&'static str, String)> = Vec::new();
    if let Some(name) = swiss.name.as_deref().filter(|name| !name.is_empty()) {
        form.push(("name", name.to_string()));
    }
    form.push(("clock.limit", swiss.clock_limit.to_string()));
    form.push(("clock.increment", swiss.clock_increment.to_string()));
    form.push(("nbRounds", swiss.nb_rounds.to_string()));
    if let Some(at) = swiss.starts_at {
        form.push(("startsAt", at.to_string()));
    }
    if let Some(interval) = swiss.round_interval {
        form.push(("roundInterval", interval.to_string()));
    }
    form.push(("variant", swiss.variant.as_str().to_string()));
    form.push(("rated", swiss.rated.to_string()));
    if let Some(password) = swiss.password.as_deref().filter(|value| !value.is_empty()) {
        form.push(("password", password.to_string()));
    }
    if let Some(description) = swiss
        .description
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        form.push(("description", description.to_string()));
    }
    form
}

/// Posts a Swiss event's form to `path` as `account`, read back as a summary.
async fn post_swiss(
    lichess: &Lichess,
    account: &str,
    path: String,
    swiss: &NewSwiss,
    team: Option<TournamentTeam>,
) -> CoreResult<Reply<TournamentSummary>> {
    let form = swiss_form(swiss);
    lichess
        .as_account(account, UsageKind::Tournament, |auth| async move {
            let raw: Loose<RawSwiss> = lichess
                .client()
                .post(&path, &auth)
                .form(&form)
                .read_json()
                .await?;
            let raw = raw.0.ok_or_else(|| {
                CoreError::new(
                    "Lichess saved the Swiss event but sent details KChess could not read.",
                )
            })?;
            Ok(swiss_read(raw, team).0)
        })
        .await
}

/// Creates a Swiss event for `team`, a team `account` leads.
pub async fn create_swiss(
    lichess: &Lichess,
    account: &str,
    team: &str,
    swiss: &NewSwiss,
) -> CoreResult<Reply<TournamentSummary>> {
    let path = format!("/api/swiss/new/{}", path_segment(team));
    let team = TournamentTeam {
        id: team.to_string(),
        name: team.to_string(),
    };
    post_swiss(lichess, account, path, swiss, Some(team)).await
}

/// Edits a Swiss event `account` made.
pub async fn update_swiss(
    lichess: &Lichess,
    account: &str,
    id: &str,
    swiss: &NewSwiss,
) -> CoreResult<Reply<TournamentSummary>> {
    let path = format!("/api/swiss/{}/edit", path_segment(id));
    post_swiss(lichess, account, path, swiss, None).await
}

/// Starts the next round of a Swiss event `account` made at `date` (milliseconds since the
/// epoch). Lichess answers 204.
pub async fn schedule_swiss_round(
    lichess: &Lichess,
    account: &str,
    id: &str,
    date: u64,
) -> CoreResult<Reply<()>> {
    let path = format!("/api/swiss/{}/schedule-next-round", path_segment(id));
    let form = [("date", date.to_string())];
    lichess
        .as_account(account, UsageKind::Tournament, |auth| async move {
            lichess.client().post(&path, &auth).form(&form).send().await
        })
        .await
}

/// A Swiss event's Tournament Report File (FIDE's format) is a few lines a player and round.
const TRF_LIMIT: TextLimit<'static> = TextLimit {
    utf16_units: 4 * 1024 * 1024,
    message: "The tournament report is too large.",
};

/// A Swiss event in FIDE's Tournament Report File format.
pub async fn swiss_trf(lichess: &Lichess, id: &str) -> CoreResult<String> {
    let path = format!("/swiss/{}.trf", path_segment(id));
    lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Tournament))
        .accept("text/plain")
        .read_text(Some(TRF_LIMIT))
        .await
}

/// The games of an arena or Swiss event as PGN, handed to `on_text` as they arrive, with each
/// move's clock, the evals of the games Lichess analysed and the openings named.
pub async fn tournament_games(
    lichess: &Lichess,
    system: TournamentSystem,
    id: &str,
    cancel: &CancellationToken,
    on_text: &mut (dyn FnMut(&str) -> CoreResult<()> + Send),
) -> CoreResult<()> {
    let path = format!("/api/{}/{}/games", system_path(system), path_segment(id));
    lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Games))
        .query(&[("clocks", "true"), ("evals", "true"), ("opening", "true")])
        .accept("application/x-chess-pgn")
        .lane(Lane::Export)
        .cancel(cancel)
        .chunks(on_text)
        .await
}
