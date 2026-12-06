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
use serde_json::Number;

use super::decode::{Entries, List, Loose, Millis, Text, present};
// The calls name the teams' module as they did when this was one file.
use super::teams;
use kchess_contracts::types::TournamentSystem;
pub use kchess_contracts::types::{
    NewArena, NewSwiss, PlayedTournament, TeamBattle, TeamPlayer, TeamStanding, TournamentClock,
    TournamentClocks, TournamentCondition, TournamentDetail, TournamentExtras, TournamentFeatured,
    TournamentGame, TournamentList, TournamentMe, TournamentPlayer, TournamentPodium,
    TournamentStanding, TournamentStats, TournamentSummary, TournamentTeam, TournamentVerdicts,
};
use kchess_domain::js;
use kchess_domain::named::Named;
use kchess_domain::variant::Variant;

mod arena;
mod event;
mod list;
mod standings;
mod swiss;
mod team_battle;

pub use arena::{arena_extras, arena_form, create_tournament, update_tournament};
pub use event::{
    join_tournament, leave_tournament, terminate_tournament, tournament, tournament_games,
    tournament_signed,
};
pub use list::{created_tournaments, played_tournaments, tournaments};
pub(crate) use list::{team_arenas, team_swiss};
pub use standings::tournament_results;
pub use swiss::{create_swiss, schedule_swiss_round, swiss_trf, update_swiss};
pub use team_battle::{tournament_teams, update_team_battle};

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

/// The first `max` UTF-16 units of `text`, as every Lichess text is cut.
fn first_units(text: &str, max: usize) -> String {
    js::slice_utf16(text, max).to_string()
}

/// The path piece of a system's endpoints: `tournament` (arenas) or `swiss`.
fn system_path(system: TournamentSystem) -> &'static str {
    if system == TournamentSystem::Arena {
        "tournament"
    } else {
        "swiss"
    }
}
