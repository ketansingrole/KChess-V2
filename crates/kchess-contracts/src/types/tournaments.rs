//! Lichess tournaments: lists, standings, an arena's detail and the ones joined.

use super::*;

union!(#[doc = "Lifecycle stage of a tournament."] TournamentStatus { Created = "created", Started = "started", Finished = "finished" });

/// A tournament's clock: seconds and seconds per move.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct TournamentClock {
    pub limit: Number,
    pub increment: Number,
}

/// The team a Swiss event belongs to.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct TournamentTeam {
    pub id: String,
    pub name: String,
}

/// An arena or Swiss tournament in a list.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TournamentSummary {
    pub id: String,
    pub system: TournamentSystem,
    pub name: String,
    pub status: TournamentStatus,
    /// Lichess's variant key; one KChess does not play is kept as Lichess sent it.
    pub variant: Named<Variant>,
    pub variant_name: String,
    pub rated: bool,
    pub clock: TournamentClock,
    /// Length of an arena in minutes; Swiss events have rounds instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nb_rounds: Option<Number>,
    pub nb_players: Number,
    pub starts_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finishes_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<TournamentTeam>,
    /// The Board API can play its games and KChess knows its variant.
    pub playable: bool,
    /// Why it cannot be played here, when it cannot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perf: Option<Named<Perf>>,
    /// How often Lichess runs it (`hourly`, `eastern`, `weekly`…); absent for player-made events.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freq: Option<String>,
    /// Only players rated at most this may join.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_rating: Option<Number>,
}

/// The tournaments of the timeline, and notes about what could not be read.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TournamentList {
    pub arenas: Vec<TournamentSummary>,
    pub swiss: Vec<TournamentSummary>,
    /// Teams of the account whose Swiss events could not be read, and other notes.
    pub problems: Vec<String>,
    /// The account's teams it leads, for which it may create Swiss events.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub led_teams: Vec<TournamentTeam>,
}

/// One row of a leaderboard.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TournamentStanding {
    pub rank: Number,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<Number>,
    /// Arena score sheet: one digit per game, newest last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fire: Option<bool>,
    /// A finished arena's result: the rating the player performed at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub performance: Option<Number>,
    /// A team battle: the player's team.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<String>,
}

/// One player of a team battle's team, with what they scored for it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct TeamPlayer {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<Number>,
}

/// One team of a team battle's standings, with its top players.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct TeamStanding {
    pub rank: Number,
    pub id: String,
    pub score: Number,
    pub players: Vec<TeamPlayer>,
}

/// A team battle's teams and how many of each team's leaders score.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TeamBattle {
    pub teams: Vec<TournamentTeam>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nb_leaders: Option<Number>,
    /// The battle's teams the signed-in account is in: those it may join with.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub join_with: Vec<String>,
}

/// An arena a player played, with their place in it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlayedTournament {
    pub tournament: TournamentSummary,
    pub rank: Number,
    pub score: Number,
    pub games: Number,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub performance: Option<Number>,
}

/// A player of an arena's featured game or of a game in progress.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TournamentPlayer {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rank: Option<Number>,
}

/// A game between two tournament players, with their current ranks.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct TournamentGame {
    pub id: String,
    pub white: TournamentPlayer,
    pub black: TournamentPlayer,
}

/// Seconds left on each clock.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct TournamentClocks {
    pub white: Number,
    pub black: Number,
}

/// The top game being played now in an arena.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TournamentFeatured {
    pub id: String,
    pub fen: String,
    #[serde(with = "kchess_domain::color::by_name")]
    #[schemars(with = "kchess_domain::color::ColorName")]
    pub orientation: Color,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_move: Option<String>,
    pub white: TournamentPlayer,
    pub black: TournamentPlayer,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clocks: Option<TournamentClocks>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TournamentPodium {
    pub name: String,
    pub rank: Number,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub performance: Option<Number>,
}

/// An arena's totals once it has finished.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TournamentStats {
    pub games: Number,
    pub white_wins: Number,
    pub black_wins: Number,
    pub draws: Number,
    pub berserks: Number,
    pub average_rating: Number,
}

/// What an arena's detail adds: the games being played and, once it has finished, its results.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TournamentExtras {
    /// The top game being played now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub featured: Option<TournamentFeatured>,
    /// Games being played now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duels: Option<Vec<TournamentGame>>,
    /// The top three once it has finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub podium: Option<Vec<TournamentPodium>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stats: Option<TournamentStats>,
}

/// The account's entry in a tournament.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TournamentMe {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rank: Option<Number>,
    pub withdraw: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_id: Option<String>,
}

/// One entry condition and whether the account meets it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct TournamentCondition {
    pub condition: String,
    pub verdict: String,
}

/// Entry conditions and whether the account meets them.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct TournamentVerdicts {
    pub accepted: bool,
    pub list: Vec<TournamentCondition>,
}

/// One tournament, with the leaderboard, the games being played and (when finished) its results.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TournamentDetail {
    #[serde(flatten)]
    pub summary: TournamentSummary,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds_to_start: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds_to_finish: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub berserkable: Option<bool>,
    pub standing: Vec<TournamentStanding>,
    /// The leaderboard page shown (10 players each).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standing_page: Option<Number>,
    /// You, when the account you asked as has joined.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub me: Option<TournamentMe>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdicts: Option<TournamentVerdicts>,
    /// Swiss: when the next round starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_round_in: Option<Number>,
    /// Who made it, as Lichess names them (lower case).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_by: Option<String>,
    /// An arena played as a team battle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team_battle: Option<TeamBattle>,
    #[serde(flatten)]
    pub extras: TournamentExtras,
}

/// An arena to create on Lichess.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NewArena {
    /// Empty for a random Grandmaster name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Minutes on each clock.
    pub clock_time: f64,
    pub clock_increment: f64,
    pub minutes: f64,
    /// Minutes from now, unless `startDate` is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_minutes: Option<f64>,
    /// Milliseconds since the Unix epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_date: Option<i64>,
    pub variant: Variant,
    pub rated: bool,
    /// An entry code players must type to join.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// A Swiss event to create on Lichess for a team, or the new settings of one.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NewSwiss {
    /// Empty for a random Grandmaster name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Seconds on each clock.
    pub clock_limit: u32,
    /// Seconds added each move.
    pub clock_increment: u32,
    pub nb_rounds: u32,
    /// Milliseconds since the Unix epoch; ten minutes from now when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts_at: Option<i64>,
    /// Seconds between rounds: absent (or -1) for Lichess's choice, 99999999 for rounds started
    /// by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round_interval: Option<i64>,
    pub variant: Variant,
    pub rated: bool,
    /// An entry code players must type to join.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// A tournament joined from KChess, kept until it ends so its account's event stream stays open.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct JoinedTournament {
    pub system: TournamentSystem,
    pub id: String,
    /// The account that joined it.
    pub account: String,
    pub name: String,
    /// When it ends (or a day after joining a Swiss), in milliseconds since the epoch.
    #[serde(with = "js_number")]
    #[schemars(with = "f64")]
    pub until: f64,
}

impl JoinedTournament {
    /// Joined by `account`, compared without case.
    pub fn joined_by(&self, account: &str) -> bool {
        self.account.eq_ignore_ascii_case(account)
    }
}

/// A game of a bulk pairing: its id and its players' names.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
pub struct BulkGame {
    pub id: String,
    pub white: String,
    pub black: String,
}

/// Games Lichess creates at once between pairs of players (`/api/bulk-pairing`), scheduled by
/// the account that made them. Times are milliseconds since the Unix epoch.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BulkPairing {
    pub id: String,
    pub games: Vec<BulkGame>,
    /// Lichess's variant key; one KChess does not play is kept as Lichess sent it.
    pub variant: Named<Variant>,
    /// Seconds on each clock and added each move; none for correspondence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock: Option<BulkClock>,
    pub rated: bool,
    /// When the games are created.
    pub pair_at: i64,
    /// When they were, once they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired_at: Option<i64>,
    /// When their clocks start on their own; never when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_clocks_at: Option<i64>,
    pub scheduled_at: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, schemars::JsonSchema)]
pub struct BulkClock {
    pub limit: u32,
    pub increment: u32,
}

/// Two players to pair: the first takes White.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
pub struct BulkPair {
    pub white: String,
    pub black: String,
}

/// An extra rule of a bulk pairing's games, as Lichess names it.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, schemars::JsonSchema)]
pub enum BulkRule {
    #[serde(rename = "noAbort")]
    NoAbort,
    #[serde(rename = "noRematch")]
    NoRematch,
    #[serde(rename = "noGiveTime")]
    NoGiveTime,
    #[serde(rename = "noClaimWin")]
    NoClaimWin,
    #[serde(rename = "noEarlyDraw")]
    NoEarlyDraw,
}

impl BulkRule {
    pub const ALL: [BulkRule; 5] = [
        BulkRule::NoAbort,
        BulkRule::NoRematch,
        BulkRule::NoGiveTime,
        BulkRule::NoClaimWin,
        BulkRule::NoEarlyDraw,
    ];

    /// Lichess's name for it.
    pub fn key(self) -> &'static str {
        match self {
            BulkRule::NoAbort => "noAbort",
            BulkRule::NoRematch => "noRematch",
            BulkRule::NoGiveTime => "noGiveTime",
            BulkRule::NoClaimWin => "noClaimWin",
            BulkRule::NoEarlyDraw => "noEarlyDraw",
        }
    }
}

/// A bulk pairing to schedule. Every player is an account connected here: Lichess takes each
/// player's own login, and KChess holds only those of its accounts.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NewBulkPairing {
    pub pairs: Vec<BulkPair>,
    /// A clock, or `days` a move for correspondence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock: Option<BulkClock>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<u32>,
    pub rated: bool,
    pub variant: Variant,
    /// A position to start from (standard chess).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fen: Option<String>,
    /// When the games are created; now when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair_at: Option<i64>,
    /// When their clocks start on their own; when the players move when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_clocks_at: Option<i64>,
    /// The message each player gets, with `{game}` (and `{opponent}`); Lichess's own when unset,
    /// none when `{noMessage}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<BulkRule>,
}
